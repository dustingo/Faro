---- MODULE UpdaterAndPty ----
EXTENDS Naturals

CONSTANTS MODE \* "OLD" reproduces INV-UPD-01 & INV-PTY-01; "FIXED" proves bounded safety

VARIABLES
    attempt1_state,     \* "idle" | "staging" | "cancelled" | "cleaned"
    attempt2_state,     \* "idle" | "staging" | "ready" | "corrupted"
    attempt2_dir_alive, \* BOOLEAN
    pty_unacked,        \* Nat: chunks in-flight without flow-control block
    pty_in_channel      \* Nat: actual chunks sitting unread in UI channel

vars == <<attempt1_state, attempt2_state, attempt2_dir_alive, pty_unacked, pty_in_channel>>

CAP == 8 \* 2 * BATCH (BATCH = 4)

Init ==
    /\ attempt1_state = "idle"
    /\ attempt2_state = "idle"
    /\ attempt2_dir_alive = FALSE
    /\ pty_unacked = 0
    /\ pty_in_channel = 0

\* Updater staging attempt 1 & cancel + retry attempt 2
StartAttempt1 ==
    /\ attempt1_state = "idle"
    /\ attempt1_state' = "staging"
    /\ UNCHANGED <<attempt2_state, attempt2_dir_alive, pty_unacked, pty_in_channel>>

CancelAttempt1 ==
    /\ attempt1_state = "staging"
    /\ attempt1_state' = "cancelled"
    /\ UNCHANGED <<attempt2_state, attempt2_dir_alive, pty_unacked, pty_in_channel>>

StartAttempt2 ==
    /\ attempt1_state = "cancelled"
    /\ attempt2_state = "idle"
    /\ attempt2_state' = "staging"
    /\ attempt2_dir_alive' = TRUE
    /\ UNCHANGED <<attempt1_state, pty_unacked, pty_in_channel>>

CleanupAttempt1 ==
    /\ attempt1_state = "cancelled"
    /\ attempt1_state' = "cleaned"
    /\ IF MODE = "OLD" /\ attempt2_dir_alive
       THEN \* Old updater.rs:440 shared stage-{ver}-{pid}: attempt 1 deletes attempt 2's dir!
            /\ attempt2_dir_alive' = FALSE
            /\ attempt2_state' = "corrupted"
       ELSE \* Fixed: unique per-attempt nonce/seq isolates directories
            /\ attempt2_dir_alive' = attempt2_dir_alive
            /\ attempt2_state' = attempt2_state
    /\ UNCHANGED <<pty_unacked, pty_in_channel>>

\* PTY pump sends 1 chunk if pty_unacked < CAP
PtySendChunk ==
    /\ pty_unacked < CAP
    /\ pty_in_channel < 20 \* bound model state space
    /\ pty_unacked' = pty_unacked + 1
    /\ pty_in_channel' = pty_in_channel + 1
    /\ UNCHANGED <<attempt1_state, attempt2_state, attempt2_dir_alive>>

\* UI consumes 1 chunk and calls pty_parsed()
UiConsumeChunk ==
    /\ pty_in_channel > 0
    /\ pty_in_channel' = pty_in_channel - 1
    /\ pty_unacked' =
        IF MODE = "OLD"
        THEN \* Old pty.rs:43-48 subtracted BATCH(4) on every single 1-chunk receipt!
             IF pty_unacked >= 4 THEN pty_unacked - 4 ELSE 0
        ELSE \* Fixed: 1:1 accounting
             IF pty_unacked >= 1 THEN pty_unacked - 1 ELSE 0
    /\ UNCHANGED <<attempt1_state, attempt2_state, attempt2_dir_alive>>

Next ==
    \/ StartAttempt1
    \/ CancelAttempt1
    \/ StartAttempt2
    \/ CleanupAttempt1
    \/ PtySendChunk
    \/ UiConsumeChunk

Spec == Init /\ [][Next]_vars

RetryNeverCorrupted == attempt2_state # "corrupted"
PtyBackpressureBounded == pty_in_channel <= CAP

====
