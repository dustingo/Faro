---- MODULE UpdaterAndPty_TTrace_1798188379 ----
EXTENDS Sequences, TLCExt, Toolbox, Naturals, TLC, UpdaterAndPty

_expression ==
    LET UpdaterAndPty_TEExpression == INSTANCE UpdaterAndPty_TEExpression
    IN UpdaterAndPty_TEExpression!expression
----

_trace ==
    LET UpdaterAndPty_TETrace == INSTANCE UpdaterAndPty_TETrace
    IN UpdaterAndPty_TETrace!trace
----

_inv ==
    ~(
        TLCGet("level") = Len(_TETrace)
        /\
        pty_unacked = (0)
        /\
        attempt2_dir_alive = (FALSE)
        /\
        attempt2_state = ("corrupted")
        /\
        pty_in_channel = (0)
        /\
        attempt1_state = ("cleaned")
    )
----

_init ==
    /\ pty_unacked = _TETrace[1].pty_unacked
    /\ pty_in_channel = _TETrace[1].pty_in_channel
    /\ attempt1_state = _TETrace[1].attempt1_state
    /\ attempt2_dir_alive = _TETrace[1].attempt2_dir_alive
    /\ attempt2_state = _TETrace[1].attempt2_state
----

_next ==
    /\ \E i,j \in DOMAIN _TETrace:
        /\ \/ /\ j = i + 1
              /\ i = TLCGet("level")
        /\ pty_unacked  = _TETrace[i].pty_unacked
        /\ pty_unacked' = _TETrace[j].pty_unacked
        /\ pty_in_channel  = _TETrace[i].pty_in_channel
        /\ pty_in_channel' = _TETrace[j].pty_in_channel
        /\ attempt1_state  = _TETrace[i].attempt1_state
        /\ attempt1_state' = _TETrace[j].attempt1_state
        /\ attempt2_dir_alive  = _TETrace[i].attempt2_dir_alive
        /\ attempt2_dir_alive' = _TETrace[j].attempt2_dir_alive
        /\ attempt2_state  = _TETrace[i].attempt2_state
        /\ attempt2_state' = _TETrace[j].attempt2_state

\* Uncomment the ASSUME below to write the states of the error trace
\* to the given file in Json format. Note that you can pass any tuple
\* to `JsonSerialize`. For example, a sub-sequence of _TETrace.
    \* ASSUME
    \*     LET J == INSTANCE Json
    \*         IN J!JsonSerialize("UpdaterAndPty_TTrace_1798188379.json", _TETrace)

=============================================================================

 Note that you can extract this module `UpdaterAndPty_TEExpression`
  to a dedicated file to reuse `expression` (the module in the 
  dedicated `UpdaterAndPty_TEExpression.tla` file takes precedence 
  over the module `UpdaterAndPty_TEExpression` below).

---- MODULE UpdaterAndPty_TEExpression ----
EXTENDS Sequences, TLCExt, Toolbox, Naturals, TLC, UpdaterAndPty

expression == 
    [
        \* To hide variables of the `UpdaterAndPty` spec from the error trace,
        \* remove the variables below.  The trace will be written in the order
        \* of the fields of this record.
        pty_unacked |-> pty_unacked
        ,pty_in_channel |-> pty_in_channel
        ,attempt1_state |-> attempt1_state
        ,attempt2_dir_alive |-> attempt2_dir_alive
        ,attempt2_state |-> attempt2_state
        
        \* Put additional constant-, state-, and action-level expressions here:
        \* ,_stateNumber |-> _TEPosition
        \* ,_pty_unackedUnchanged |-> pty_unacked = pty_unacked'
        
        \* Format the `pty_unacked` variable as Json value.
        \* ,_pty_unackedJson |->
        \*     LET J == INSTANCE Json
        \*     IN J!ToJson(pty_unacked)
        
        \* Lastly, you may build expressions over arbitrary sets of states by
        \* leveraging the _TETrace operator.  For example, this is how to
        \* count the number of times a spec variable changed up to the current
        \* state in the trace.
        \* ,_pty_unackedModCount |->
        \*     LET F[s \in DOMAIN _TETrace] ==
        \*         IF s = 1 THEN 0
        \*         ELSE IF _TETrace[s].pty_unacked # _TETrace[s-1].pty_unacked
        \*             THEN 1 + F[s-1] ELSE F[s-1]
        \*     IN F[_TEPosition - 1]
    ]

=============================================================================



Parsing and semantic processing can take forever if the trace below is long.
 In this case, it is advised to uncomment the module below to deserialize the
 trace from a generated binary file.

\*
\*---- MODULE UpdaterAndPty_TETrace ----
\*EXTENDS IOUtils, TLC, UpdaterAndPty
\*
\*trace == IODeserialize("UpdaterAndPty_TTrace_1798188379.bin", TRUE)
\*
\*=============================================================================
\*

---- MODULE UpdaterAndPty_TETrace ----
EXTENDS TLC, UpdaterAndPty

trace == 
    <<
    ([pty_unacked |-> 0,attempt2_dir_alive |-> FALSE,attempt2_state |-> "idle",pty_in_channel |-> 0,attempt1_state |-> "idle"]),
    ([pty_unacked |-> 0,attempt2_dir_alive |-> FALSE,attempt2_state |-> "idle",pty_in_channel |-> 0,attempt1_state |-> "staging"]),
    ([pty_unacked |-> 0,attempt2_dir_alive |-> FALSE,attempt2_state |-> "idle",pty_in_channel |-> 0,attempt1_state |-> "cancelled"]),
    ([pty_unacked |-> 0,attempt2_dir_alive |-> TRUE,attempt2_state |-> "staging",pty_in_channel |-> 0,attempt1_state |-> "cancelled"]),
    ([pty_unacked |-> 0,attempt2_dir_alive |-> FALSE,attempt2_state |-> "corrupted",pty_in_channel |-> 0,attempt1_state |-> "cleaned"])
    >>
----


=============================================================================

---- CONFIG UpdaterAndPty_TTrace_1798188379 ----
CONSTANTS
    MODE = "OLD"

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
\* Generated on Fri Dec 25 16:46:19 CST 2026