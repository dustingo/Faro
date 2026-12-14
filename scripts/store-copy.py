"""Copy a live Faro SQLite database (including WAL) to a new file. Never overwrite."""
import argparse, os, pathlib, sqlite3
from contextlib import closing

def open_source(src):
    # A closed WAL database may have no -shm or -wal files. Some SQLite
    # builds need a writable connection to recreate them on first read.
    for mode in ("ro", "rw"):
        try:
            conn = sqlite3.connect(src.as_uri() + "?mode=" + mode, uri=True)
            try:
                conn.execute("PRAGMA query_only = ON")
                conn.execute("PRAGMA schema_version").fetchone()
                return conn
            except BaseException:
                conn.close()
                raise
        except sqlite3.OperationalError as error:
            code = getattr(error, "sqlite_errorcode", 0) & 0xff
            if mode != "ro" or not (code == 14 or "unable to open database file" in str(error)):
                raise


def copy_db(src,dest):
    src=pathlib.Path(src).resolve(strict=True)
    dest=pathlib.Path(dest).absolute()
    dest.parent.mkdir(mode=0o700,parents=True,exist_ok=True)
    if any(pathlib.Path(str(dest)+suffix).exists() for suffix in ("-wal","-shm","-journal")):
        raise FileExistsError("Target has existing SQLite sidecars")
    fd=os.open(dest,os.O_WRONLY|os.O_CREAT|os.O_EXCL,0o600)
    os.close(fd)
    try:
        with closing(open_source(src)) as live, closing(sqlite3.connect(dest)) as saved:
            if live.execute("SELECT count(*) FROM sqlite_master WHERE type='table' AND name IN ('bots','bot_runs','schedules')").fetchone()[0]!=3:
                raise ValueError("Expected a Faro workspace")
            live.backup(saved,pages=512)
            if saved.execute("pragma integrity_check").fetchone()!=("ok",):
                raise ValueError("Integrity check failed")
            if saved.execute("pragma foreign_key_check").fetchone():
                raise ValueError("Foreign key check failed")
    except BaseException:
        dest.unlink(missing_ok=True)
        raise
    print("Verified SQLite copy:",dest)
if __name__=="__main__":
    args=argparse.ArgumentParser(description=__doc__)
    args.add_argument("source")
    args.add_argument("destination")
    opts=args.parse_args()
    copy_db(opts.source,opts.destination)

