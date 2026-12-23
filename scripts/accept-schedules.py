"""Schedule exactly one synthetic task per passing accept-models fixture."""
import argparse,datetime,json,os,pathlib,sqlite3,subprocess,time,shutil
ap=argparse.ArgumentParser()
ap.add_argument("binary",type=pathlib.Path)
ap.add_argument("output",type=pathlib.Path)
ap.add_argument("fixtures",nargs="+",type=pathlib.Path)
ap.add_argument("--live",action="store_true",required=True)
args=ap.parse_args()
target=args.output.resolve()
target.mkdir(mode=0o700,parents=True,exist_ok=False)
env={k:v for k,v in os.environ.items() if not k.startswith(("FARO_","NOTIFY_","WEBHOOK_"))}
env.update(NOTIFY_ENABLED="false",FARO_DB=str(target/"faro.db"),FARO_REPORTS_DIR=str(target/"reports"),FARO_EXCLUDE_CLIS="agy")
cmd=[str(args.binary.resolve()),"--data-dir",str(target)]
def call(*parts):
    subprocess.run(cmd+list(parts),env=env,cwd=target,check=True,timeout=15,stdout=subprocess.DEVNULL)
call("bots","list")
db=sqlite3.connect(target/"faro.db",timeout=15)
providers=[]
for directory in args.fixtures:
    report=json.loads((directory/"summary.json").read_text())
    for result in report["checks"]:
        name=result["provider"]
        if not result.get("matched") or name not in ["pi","claude","codex","gemini"]: continue
        assert name not in providers
        providers.append(name)
        exe=shutil.which(name)
        assert exe
        call("bots","create","--id",name,"--name",name,"--bot-type","agent_task","--params",json.dumps({
            "instruction":"Return only SCHEDULE_"+name.upper()+"_59. Do not call any tools.","timeout_seconds":50}))
        cfg=json.loads(db.execute("SELECT config_json FROM bots WHERE id=?",[name]).fetchone()[0])
        cfg.update(memory_enabled=False,inherit_agent_runtime=False,agent_runtime={"cli_id":name,"command":exe,"model":result.get("model","").replace("default","")})
        with db: db.execute("UPDATE bots SET config_json=? WHERE id=?",(json.dumps(cfg),name))
assert providers
now=datetime.datetime.now().astimezone()
when=(now+datetime.timedelta(seconds=70)).strftime("%Y-%m-%dT%H:%M")
call("schedules","create","--id","once","--name","QA","--bots",",".join(providers),"--recurrence","once:"+when)
print("Scheduled",providers,when,flush=True)
with (target/"daemon.log").open("w") as log:
    process=subprocess.Popen(cmd+["daemon"],cwd=target,env=env,stdout=log,stderr=log)
    try:
        for i in range(85+len(providers)*55):
            if process.poll() is not None: raise RuntimeError("daemon exited")
            if not db.execute("SELECT enabled FROM schedules WHERE id='once'").fetchone()[0]: break
            time.sleep(1)
    finally:
        process.terminate()
        try:
            process.wait(timeout=10)
        except subprocess.TimeoutExpired:
            process.kill()
            process.wait()
summary=[]
for name,status,trigger,body in db.execute("SELECT bot_id,status,trigger_type,digest_json FROM bot_runs"):
    rows=json.loads(body)["payload"]["observations"]
    ok=bool(rows and rows[0]["payload"].get("text","").strip()=="SCHEDULE_"+name.upper()+"_59")
    summary.append(dict(bot=name,status=status,trigger=trigger,matched=ok))
print(summary)
(target/"summary.json").write_text(json.dumps(summary,indent=2))
assert sorted(x["bot"] for x in summary)==sorted(providers)
assert all(x["status"]=="ok" and x["trigger"]=="schedule" and x["matched"] for x in summary)

