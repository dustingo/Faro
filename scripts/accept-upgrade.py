"""Exercise an offline upgrade, backup and restore with synthetic fixtures only."""
import json, os, pathlib, sqlite3, subprocess, sys, uuid
from contextlib import closing
base,candidate,root=map(lambda s:pathlib.Path(s).resolve(),sys.argv[1:])
root.mkdir(mode=0o700,parents=True,exist_ok=False)
old = root/"old.db"
current = root/"current.db"
restored = root/"restore.db"
secret="fixture-"+uuid.uuid4().hex
def run(binary,db,*args):
    env={"PATH":"/usr/bin:/bin","HOME":os.environ["HOME"],"FARO_DB":str(db),
         "FARO_REPORTS_DIR":str(root/"reports"),"NOTIFY_ENABLED":"false","FARO_EXCLUDE_CLIS":"agy"}
    return subprocess.check_output([binary,"--data-dir",root,*args],env=env,cwd=root,timeout=25,text=True)
def copy(source,dest):
    subprocess.run([sys.executable,pathlib.Path(__file__).with_name("store-copy.py"),source,dest],check=True)
def inventory(path):
    with closing(sqlite3.connect(path)) as c:
        return dict(bots=c.execute("SELECT id,name,enabled FROM bots ORDER BY id").fetchall(),
                plans=c.execute("SELECT id,enabled,recurrence,bot_ids_json FROM schedules").fetchall(),
                runs=c.execute("SELECT id,bot_id,status,is_read,starred FROM bot_runs").fetchall())
run(base,old,"bots","create","--bot-type","agent_task","--id","news","--name","News","--params",'{"instruction":"sample"}')
run(base,old,"bots","create","--bot-type","cli_task","--id","backup","--name","Backup","--params",json.dumps({
    "script_command":"/bin/sh","script_args":["-c","printf 'success'; printf '%s' \"$TEST_TOKEN\" >&2"]}))
run(base,old,"schedules","create","--id","daily","--name","Daily","--bots","backup,news","--recurrence","monthly:2")
run(base,old,"bots","run","backup","--json")
with closing(sqlite3.connect(old)) as db:
    db.execute("UPDATE bot_runs SET is_read=1,starred=1")
    db.execute("UPDATE bots SET config_json=json_set(config_json,'$.agent_runtime',json(?)) WHERE id='news'",
              [json.dumps({"cli_id":"codex","model":"sample-model","command":"codex"})])
    db.execute("UPDATE bots SET config_json=json_set(config_json,'$.execution',json(?)) WHERE id='backup'",
              [json.dumps({"env":{"TEST_TOKEN":secret},"output_dir":str(root/"exports")})])
    db.execute("INSERT OR REPLACE INTO settings VALUES ('app_settings',?,datetime('now'))",[json.dumps({"llm_api_key":secret})])
    db.commit()
    assert db.execute("SELECT count(*) FROM settings WHERE key='vault_id'").fetchone()[0]==0
    copy(old,current)
before=inventory(old)
for path in [current,restored]:
    if path==restored: copy(current,restored)
    for _ in range(2):
        listing=run(candidate,path,"bots","list","--json")
        assert secret not in listing and "sample-model" in listing
        assert secret not in run(candidate,path,"config","show","--json")
        assert before==inventory(path)
    if sys.platform=="darwin":
        assert secret.encode() not in path.read_bytes()
assert secret not in run(candidate,restored,"bots","run","backup","--json")
with closing(sqlite3.connect(restored)) as db:
    output=db.execute("SELECT digest_json FROM bot_runs ORDER BY id DESC LIMIT 1").fetchone()[0]
    assert secret not in output and "[REDACTED]" in output
    assert secret not in pathlib.Path(json.loads(output)["payload"]["exported"]).read_text()
assert inventory(old)==before
print("PASS upgrade x2 / restore x2 / schedule / history / star / model / script / redaction")

