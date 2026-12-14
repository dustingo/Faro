"""Run an isolated local Faro daemon for a bounded period. No model or webhook."""
import argparse, datetime, hashlib, json, os, pathlib, shutil, signal, sqlite3, subprocess, time

def iso(ts):
    return datetime.datetime.fromtimestamp(ts).astimezone().isoformat(timespec="seconds")

def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("binary", type=pathlib.Path)
    ap.add_argument("output", type=pathlib.Path)
    ap.add_argument("--hours", type=float, default=72)
    args = ap.parse_args()
    if not 0 < args.hours <= 72:
        ap.error("duration must be in (0, 72]")
    target = args.output.resolve()
    target.mkdir(mode=0o700, parents=True, exist_ok=False)
    exe = shutil.copy2(args.binary, target / "faro")
    data = target / "data"
    env = dict(PATH="/usr/bin:/bin", HOME=str(target), NOTIFY_ENABLED="false",
               FARO_DB=str(data / "faro.db"), FARO_REPORTS_DIR=str(data / "reports"))
    cmd = [str(exe), "--data-dir", str(data)]
    def call(*parts):
        subprocess.run(cmd + list(parts), env=env, cwd=target, check=True, timeout=25)
    call("bots", "create", "--id", "pulse", "--name", "Pulse", "--bot-type", "cli_task",
         "--params", json.dumps(dict(script_command="/usr/bin/printf",script_args=["FARO_PULSE"])))
    settings = dict(max_runs_per_bot=0, keep_awake_on_ac_watch=False, keep_awake_while_running=False)
    db = sqlite3.connect(data/"faro.db",timeout=6)
    with db:
        db.execute("INSERT OR REPLACE INTO settings VALUES ('app_settings',?,?)",(json.dumps(settings),iso(time.time())))
    call("schedules","create","--id","minute","--name","minute","--bots","pulse","--recurrence","interval:1")
    anchor = datetime.datetime.fromisoformat(db.execute("SELECT updated_at FROM schedules WHERE id='minute'").fetchone()[0]).timestamp()
    start = time.time()
    end = start + args.hours*3600
    log = (target/"daemon.log").open("w")
    process = subprocess.Popen(cmd+["daemon"],cwd=target,env=env,stdout=log,stderr=log)
    signal.signal(signal.SIGTERM,lambda *_:process.terminate())
    info = dict(start=iso(start),end=iso(end),pid=process.pid,monitor=os.getpid(),
                binary_sha256=hashlib.sha256(exe.read_bytes()).hexdigest(),state="running")
    def report():
        temp = target/"status.tmp"
        temp.write_text(json.dumps(info,ensure_ascii=False,indent=2)+"\n")
        temp.replace(target/"status.json")
    report()
    try:
        previous = start
        while True:
            now = time.time()
            if process.poll() is not None:
                raise RuntimeError("daemon exited unexpectedly")
            sample = subprocess.check_output(["/bin/ps","-p",str(process.pid),"-o","rss=,%cpu="],text=True).split()
            if len(sample)!=2: raise RuntimeError("no process sample")
            rss,cpu = int(sample[0]),float(sample[1])
            count,fail,unique = db.execute("""SELECT count(*),coalesce(sum(status!='ok' or instr(digest_json,'FARO_PULSE')=0),0),
                count(distinct substr(started_at,1,16)) FROM bot_runs WHERE bot_id='pulse'""").fetchone()
            expected = max(0,int((now-20)//60-anchor//60))
            children = subprocess.run(["/usr/bin/pgrep","-P",str(process.pid)],capture_output=True,text=True).stdout.split()
            with (target/"samples.csv").open("a") as out:
                out.write(f"{iso(now)},{rss},{cpu},{count},{fail},{unique},{expected},{len(children)}\n")
            info.update(sample=iso(now),rss_kib=rss,cpu_pct=cpu,runs=count,failed=fail,duplicate_minutes=count-unique,
                        expected_after_grace=expected,missing=max(0,expected-unique),children=len(children),
                        max_gap_seconds=max(info.get("max_gap_seconds",0),round(now-previous,2)),
                        max_rss_kib=max(info.get("max_rss_kib",0),rss))
            previous=now
            report()
            if now>=end:
                info["state"]="review" if fail or count!=unique or info["missing"] or info["max_gap_seconds"]>90 or children else "completed"
                break
            time.sleep(min(30,end-now))
    except BaseException as exc:
        info.update(state="interrupted",error=str(exc))
        raise
    finally:
        process.terminate()
        try: process.wait(timeout=8)
        except subprocess.TimeoutExpired:
            process.kill()
            process.wait()
        db.close()
        log.close()
        info["stopped"]=iso(time.time())
        report()
if __name__=="__main__":
    main()

