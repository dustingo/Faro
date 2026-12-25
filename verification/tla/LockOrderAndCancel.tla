---- MODULE LockOrderAndCancel ----
EXTENDS Naturals, Sequences

CONSTANTS
    MODE \* "OLD" reproduces INV-SCHED-05 counterexamples; "FIXED" verifies unified protocol

VARIABLES
    bot_lock,       \* "none" | "sched" | "chain"
    file_lock,      \* "none" | "sched" | "chain"
    sched_pc,       \* "idle" | "got_first" | "running" | "skipped" | "done"
    chain_pc,       \* "idle" | "got_first" | "running" | "skipped" | "done"
    cancelled,      \* BOOLEAN
    waiter_armed,   \* BOOLEAN
    waiter_woken,   \* BOOLEAN
    leaked_lock,    \* BOOLEAN
    pending_sched,  \* BOOLEAN
    sched_woken     \* BOOLEAN

vars == <<bot_lock, file_lock, sched_pc, chain_pc, cancelled, waiter_armed, waiter_woken, leaked_lock, pending_sched, sched_woken>>

Init ==
    /\ bot_lock = "none"
    /\ file_lock = "none"
    /\ sched_pc = "idle"
    /\ chain_pc = "idle"
    /\ cancelled = FALSE
    /\ waiter_armed = FALSE
    /\ waiter_woken = FALSE
    /\ leaked_lock = FALSE
    /\ pending_sched = FALSE
    /\ sched_woken = FALSE

\* --- Scheduler acquisition ---
SchedAcquireFirst ==
    /\ sched_pc = "idle"
    /\ IF MODE = "OLD"
       THEN /\ file_lock = "none"
            /\ file_lock' = "sched"
            /\ bot_lock' = bot_lock
       ELSE /\ bot_lock = "none"
            /\ bot_lock' = "sched"
            /\ file_lock' = file_lock
    /\ sched_pc' = "got_first"
    /\ UNCHANGED <<chain_pc, cancelled, waiter_armed, waiter_woken, leaked_lock, pending_sched, sched_woken>>

SchedAcquireSecond ==
    /\ sched_pc = "got_first"
    /\ IF MODE = "OLD"
       THEN IF bot_lock = "none"
            THEN /\ bot_lock' = "sched"
                 /\ file_lock' = file_lock
                 /\ sched_pc' = "running"
                 /\ pending_sched' = pending_sched
            ELSE /\ file_lock' = "none"
                 /\ bot_lock' = bot_lock
                 /\ sched_pc' = "skipped"
                 /\ pending_sched' = TRUE
       ELSE IF file_lock = "none"
            THEN /\ file_lock' = "sched"
                 /\ bot_lock' = bot_lock
                 /\ sched_pc' = "running"
                 /\ pending_sched' = pending_sched
            ELSE /\ bot_lock' = "none"
                 /\ file_lock' = file_lock
                 /\ sched_pc' = "skipped"
                 /\ pending_sched' = TRUE
    /\ UNCHANGED <<chain_pc, cancelled, waiter_armed, waiter_woken, leaked_lock, sched_woken>>

SchedFinish ==
    /\ sched_pc = "running"
    /\ bot_lock' = "none"
    /\ file_lock' = "none"
    /\ sched_pc' = "done"
    /\ sched_woken' = IF MODE = "FIXED" /\ pending_sched THEN TRUE ELSE sched_woken
    /\ UNCHANGED <<chain_pc, cancelled, waiter_armed, waiter_woken, leaked_lock, pending_sched>>

\* --- Chain/Bridge acquisition (always bot_lock first, then file_lock) ---
ChainAcquireFirst ==
    /\ chain_pc = "idle"
    /\ bot_lock = "none"
    /\ bot_lock' = "chain"
    /\ chain_pc' = "got_first"
    /\ UNCHANGED <<file_lock, sched_pc, cancelled, waiter_armed, waiter_woken, leaked_lock, pending_sched, sched_woken>>

ChainAcquireSecond ==
    /\ chain_pc = "got_first"
    /\ IF file_lock = "none"
       THEN /\ file_lock' = "chain"
            /\ bot_lock' = bot_lock
            /\ chain_pc' = "running"
       ELSE /\ bot_lock' = "none"
            /\ file_lock' = file_lock
            /\ chain_pc' = "skipped"
    /\ UNCHANGED <<sched_pc, cancelled, waiter_armed, waiter_woken, leaked_lock, pending_sched, sched_woken>>

\* Simulated future drop / cancel while chain holds bot_lock
ChainDropOrFinish ==
    /\ chain_pc \in {"got_first", "running"}
    /\ IF MODE = "OLD"
       THEN \* Old code had no RAII guard: drop leaks bot_lock!
            /\ leaked_lock' = TRUE
            /\ file_lock' = IF file_lock = "chain" THEN "none" ELSE file_lock
            /\ bot_lock' = bot_lock
            /\ sched_woken' = sched_woken
       ELSE \* Fixed RAII BotRunGuard always releases both locks and wakes pending scheduler
            /\ leaked_lock' = FALSE
            /\ bot_lock' = "none"
            /\ file_lock' = IF file_lock = "chain" THEN "none" ELSE file_lock
            /\ sched_woken' = IF pending_sched THEN TRUE ELSE sched_woken
    /\ chain_pc' = "done"
    /\ UNCHANGED <<sched_pc, cancelled, waiter_armed, waiter_woken, pending_sched>>

\* --- CancelToken notify/enable protocol ---
ArmWaiter ==
    /\ ~waiter_armed
    /\ waiter_armed' = TRUE
    /\ waiter_woken' = IF cancelled THEN TRUE ELSE waiter_woken
    /\ UNCHANGED <<bot_lock, file_lock, sched_pc, chain_pc, cancelled, leaked_lock, pending_sched, sched_woken>>

FireCancel ==
    /\ ~cancelled
    /\ cancelled' = TRUE
    /\ waiter_woken' = IF waiter_armed THEN TRUE ELSE waiter_woken
    /\ UNCHANGED <<bot_lock, file_lock, sched_pc, chain_pc, waiter_armed, leaked_lock, pending_sched, sched_woken>>

Next ==
    \/ SchedAcquireFirst
    \/ SchedAcquireSecond
    \/ SchedFinish
    \/ ChainAcquireFirst
    \/ ChainAcquireSecond
    \/ ChainDropOrFinish
    \/ ArmWaiter
    \/ FireCancel

Spec == Init /\ [][Next]_vars /\ WF_vars(Next)

\* --- Safety Invariants ---
\* 1. Mutual exclusion: sched and chain are never simultaneously running.
MutualExclusion == ~(sched_pc = "running" /\ chain_pc = "running")

\* 2. No dual-skip livelock: both actors must never skip solely due to lock-order inversion.
NoDualSkipInversion == ~(sched_pc = "skipped" /\ chain_pc = "skipped")

\* 3. No leaked lock after completion.
NoLeakedLock ==
    ((sched_pc \in {"done", "skipped"}) /\ (chain_pc \in {"done", "skipped"})) =>
        (bot_lock = "none" /\ file_lock = "none" /\ ~leaked_lock)

\* 4. CancelToken never loses wakeup once both armed and cancelled.
CancelNeverLost == (cancelled /\ waiter_armed) => waiter_woken

\* 5. Pending schedule is woken when active holder releases lock.
PendingWokenOnRelease ==
    (pending_sched /\ chain_pc = "done" /\ sched_pc = "skipped") => sched_woken

====
