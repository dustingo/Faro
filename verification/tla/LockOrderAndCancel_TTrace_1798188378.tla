---- MODULE LockOrderAndCancel_TTrace_1798188378 ----
EXTENDS Sequences, TLCExt, Toolbox, Naturals, TLC, LockOrderAndCancel

_expression ==
    LET LockOrderAndCancel_TEExpression == INSTANCE LockOrderAndCancel_TEExpression
    IN LockOrderAndCancel_TEExpression!expression
----

_trace ==
    LET LockOrderAndCancel_TETrace == INSTANCE LockOrderAndCancel_TETrace
    IN LockOrderAndCancel_TETrace!trace
----

_inv ==
    ~(
        TLCGet("level") = Len(_TETrace)
        /\
        leaked_lock = (FALSE)
        /\
        bot_lock = ("none")
        /\
        sched_woken = (FALSE)
        /\
        waiter_woken = (TRUE)
        /\
        cancelled = (TRUE)
        /\
        file_lock = ("none")
        /\
        chain_pc = ("done")
        /\
        waiter_armed = (TRUE)
        /\
        pending_sched = (FALSE)
        /\
        sched_pc = ("done")
    )
----

_init ==
    /\ cancelled = _TETrace[1].cancelled
    /\ bot_lock = _TETrace[1].bot_lock
    /\ leaked_lock = _TETrace[1].leaked_lock
    /\ sched_woken = _TETrace[1].sched_woken
    /\ waiter_armed = _TETrace[1].waiter_armed
    /\ pending_sched = _TETrace[1].pending_sched
    /\ waiter_woken = _TETrace[1].waiter_woken
    /\ chain_pc = _TETrace[1].chain_pc
    /\ sched_pc = _TETrace[1].sched_pc
    /\ file_lock = _TETrace[1].file_lock
----

_next ==
    /\ \E i,j \in DOMAIN _TETrace:
        /\ \/ /\ j = i + 1
              /\ i = TLCGet("level")
        /\ cancelled  = _TETrace[i].cancelled
        /\ cancelled' = _TETrace[j].cancelled
        /\ bot_lock  = _TETrace[i].bot_lock
        /\ bot_lock' = _TETrace[j].bot_lock
        /\ leaked_lock  = _TETrace[i].leaked_lock
        /\ leaked_lock' = _TETrace[j].leaked_lock
        /\ sched_woken  = _TETrace[i].sched_woken
        /\ sched_woken' = _TETrace[j].sched_woken
        /\ waiter_armed  = _TETrace[i].waiter_armed
        /\ waiter_armed' = _TETrace[j].waiter_armed
        /\ pending_sched  = _TETrace[i].pending_sched
        /\ pending_sched' = _TETrace[j].pending_sched
        /\ waiter_woken  = _TETrace[i].waiter_woken
        /\ waiter_woken' = _TETrace[j].waiter_woken
        /\ chain_pc  = _TETrace[i].chain_pc
        /\ chain_pc' = _TETrace[j].chain_pc
        /\ sched_pc  = _TETrace[i].sched_pc
        /\ sched_pc' = _TETrace[j].sched_pc
        /\ file_lock  = _TETrace[i].file_lock
        /\ file_lock' = _TETrace[j].file_lock

\* Uncomment the ASSUME below to write the states of the error trace
\* to the given file in Json format. Note that you can pass any tuple
\* to `JsonSerialize`. For example, a sub-sequence of _TETrace.
    \* ASSUME
    \*     LET J == INSTANCE Json
    \*         IN J!JsonSerialize("LockOrderAndCancel_TTrace_1798188378.json", _TETrace)

=============================================================================

 Note that you can extract this module `LockOrderAndCancel_TEExpression`
  to a dedicated file to reuse `expression` (the module in the 
  dedicated `LockOrderAndCancel_TEExpression.tla` file takes precedence 
  over the module `LockOrderAndCancel_TEExpression` below).

---- MODULE LockOrderAndCancel_TEExpression ----
EXTENDS Sequences, TLCExt, Toolbox, Naturals, TLC, LockOrderAndCancel

expression == 
    [
        \* To hide variables of the `LockOrderAndCancel` spec from the error trace,
        \* remove the variables below.  The trace will be written in the order
        \* of the fields of this record.
        cancelled |-> cancelled
        ,bot_lock |-> bot_lock
        ,leaked_lock |-> leaked_lock
        ,sched_woken |-> sched_woken
        ,waiter_armed |-> waiter_armed
        ,pending_sched |-> pending_sched
        ,waiter_woken |-> waiter_woken
        ,chain_pc |-> chain_pc
        ,sched_pc |-> sched_pc
        ,file_lock |-> file_lock
        
        \* Put additional constant-, state-, and action-level expressions here:
        \* ,_stateNumber |-> _TEPosition
        \* ,_cancelledUnchanged |-> cancelled = cancelled'
        
        \* Format the `cancelled` variable as Json value.
        \* ,_cancelledJson |->
        \*     LET J == INSTANCE Json
        \*     IN J!ToJson(cancelled)
        
        \* Lastly, you may build expressions over arbitrary sets of states by
        \* leveraging the _TETrace operator.  For example, this is how to
        \* count the number of times a spec variable changed up to the current
        \* state in the trace.
        \* ,_cancelledModCount |->
        \*     LET F[s \in DOMAIN _TETrace] ==
        \*         IF s = 1 THEN 0
        \*         ELSE IF _TETrace[s].cancelled # _TETrace[s-1].cancelled
        \*             THEN 1 + F[s-1] ELSE F[s-1]
        \*     IN F[_TEPosition - 1]
    ]

=============================================================================



Parsing and semantic processing can take forever if the trace below is long.
 In this case, it is advised to uncomment the module below to deserialize the
 trace from a generated binary file.

\*
\*---- MODULE LockOrderAndCancel_TETrace ----
\*EXTENDS IOUtils, TLC, LockOrderAndCancel
\*
\*trace == IODeserialize("LockOrderAndCancel_TTrace_1798188378.bin", TRUE)
\*
\*=============================================================================
\*

---- MODULE LockOrderAndCancel_TETrace ----
EXTENDS TLC, LockOrderAndCancel

trace == 
    <<
    ([leaked_lock |-> FALSE,bot_lock |-> "none",sched_woken |-> FALSE,waiter_woken |-> FALSE,cancelled |-> FALSE,file_lock |-> "none",chain_pc |-> "idle",waiter_armed |-> FALSE,pending_sched |-> FALSE,sched_pc |-> "idle"]),
    ([leaked_lock |-> FALSE,bot_lock |-> "sched",sched_woken |-> FALSE,waiter_woken |-> FALSE,cancelled |-> FALSE,file_lock |-> "none",chain_pc |-> "idle",waiter_armed |-> FALSE,pending_sched |-> FALSE,sched_pc |-> "got_first"]),
    ([leaked_lock |-> FALSE,bot_lock |-> "sched",sched_woken |-> FALSE,waiter_woken |-> FALSE,cancelled |-> FALSE,file_lock |-> "sched",chain_pc |-> "idle",waiter_armed |-> FALSE,pending_sched |-> FALSE,sched_pc |-> "running"]),
    ([leaked_lock |-> FALSE,bot_lock |-> "none",sched_woken |-> FALSE,waiter_woken |-> FALSE,cancelled |-> FALSE,file_lock |-> "none",chain_pc |-> "idle",waiter_armed |-> FALSE,pending_sched |-> FALSE,sched_pc |-> "done"]),
    ([leaked_lock |-> FALSE,bot_lock |-> "chain",sched_woken |-> FALSE,waiter_woken |-> FALSE,cancelled |-> FALSE,file_lock |-> "none",chain_pc |-> "got_first",waiter_armed |-> FALSE,pending_sched |-> FALSE,sched_pc |-> "done"]),
    ([leaked_lock |-> FALSE,bot_lock |-> "none",sched_woken |-> FALSE,waiter_woken |-> FALSE,cancelled |-> FALSE,file_lock |-> "none",chain_pc |-> "done",waiter_armed |-> FALSE,pending_sched |-> FALSE,sched_pc |-> "done"]),
    ([leaked_lock |-> FALSE,bot_lock |-> "none",sched_woken |-> FALSE,waiter_woken |-> FALSE,cancelled |-> FALSE,file_lock |-> "none",chain_pc |-> "done",waiter_armed |-> TRUE,pending_sched |-> FALSE,sched_pc |-> "done"]),
    ([leaked_lock |-> FALSE,bot_lock |-> "none",sched_woken |-> FALSE,waiter_woken |-> TRUE,cancelled |-> TRUE,file_lock |-> "none",chain_pc |-> "done",waiter_armed |-> TRUE,pending_sched |-> FALSE,sched_pc |-> "done"])
    >>
----


=============================================================================

---- CONFIG LockOrderAndCancel_TTrace_1798188378 ----
CONSTANTS
    MODE = "FIXED"

INVARIANT
    _inv

CHECK_DEADLOCK
    \* CHECK_DEADLOCK off because of PROPERTY or INVARIANT above.
    FALSE

INIT
    _init

NEXT
    _next

CONSTANT
    _TETrace <- _trace

ALIAS
    _expression
=============================================================================
\* Generated on Fri Dec 25 16:46:18 CST 2026