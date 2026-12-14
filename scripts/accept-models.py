"""Explicit opt-in integration check. Sends synthetic prompts to local signed-in CLIs."""
import argparse, concurrent.futures, json, os, pathlib, shutil, sqlite3, subprocess, time
from datetime import datetime
import re

ap = argparse.ArgumentParser()
ap.add_argument("binary",type=pathlib.Path)
ap.add_argument("output",type=pathlib.Path)
ap.add_argument("--live",action="store_true",required=True)
ap.add_argument("--providers",nargs="+",choices=["claude","codex","gemini","pi"],default=["claude","codex","gemini","pi"])
ap.add_argument("--pi-model",default="")
args=ap.parse_args()
root=args.output.resolve()
root.mkdir(parents=True,mode=0o700,exist_ok=False)
binary=args.binary.resolve()
def check(provider):
    path=root/provider
    path.mkdir(mode=0o700)
    command=shutil.which(provider)
    if not command: return {"provider":provider,"status":"not installed"}
    env={k:v for k,v in os.environ.items() if not k.startswith(("FARO_","WEBHOOK_","NOTIFY_"))}
    env.update(NOTIFY_ENABLED="false",FARO_DB=str(path/"faro.db"),FARO_REPORTS_DIR=str(path/"reports"))
    def call(*parts):
        return subprocess.run([str(binary),"--data-dir",str(path),*parts],cwd=path,env=env,capture_output=True,text=True,timeout=95)
    token="FARO_"+provider.upper()+"_42"
    task={"instruction":f"Return exactly {token} as your answer. Do not use any tools.","timeout_seconds":65}
    call("bots","create","--bot-type","agent_task","--id",provider,"--name",provider,"--params",json.dumps(task)).check_returncode()
    db=sqlite3.connect(path/"faro.db",timeout=10)
    cfg=json.loads(db.execute("select config_json from bots").fetchone()[0])
    model=args.pi_model if provider=="pi" else ""
    cfg.update(agent_runtime=dict(cli_id=provider,command=command,model=model),inherit_agent_runtime=False,memory_enabled=False)
    with db: db.execute("update bots set config_json=?",(json.dumps(cfg),))
    started=time.time()
    result=call("bots","run",provider,"--json")
    row=db.execute("select id,status,digest_json,error from bot_runs order by id desc limit 1").fetchone()
    data=dict(provider=provider,model=model or "default",elapsed=round(time.time()-started,2),exit=result.returncode)
    if row:
        output=json.loads(row[2])
        observations=output["payload"]["observations"]
        text=observations[0]["payload"].get("text","").strip() if observations else ""
        data.update(status=row[1],matched=text==token,session=bool(observations and observations[0]["payload"].get("session")))
        if row[1]!="ok" or text!=token:
            detail=str(row[3] or "response mismatch")
            detail=re.sub(r"https?://\S+|[A-Za-z0-9_./-]{26,}","[omitted]",detail)
            data["detail"]=detail[:280]
    else: data["status"]="no record"
    db.close()
    return data

with concurrent.futures.ThreadPoolExecutor(max_workers=4) as pool:
    rows=list(pool.map(check,args.providers))
report={"time":datetime.now().astimezone().isoformat(),"checks":rows}
print(json.dumps(report,ensure_ascii=False,indent=2))
(root/"summary.json").write_text(json.dumps(report,ensure_ascii=False,indent=2)+"\n")
raise SystemExit(int(not all(row.get("matched") and row["status"]=="ok" for row in rows)))
