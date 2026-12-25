---- MODULE CreateBotAtomicity_TTrace_1798188379 ----
EXTENDS Sequences, TLCExt, Toolbox, Naturals, TLC, CreateBotAtomicity

_expression ==
    LET CreateBotAtomicity_TEExpression == INSTANCE CreateBotAtomicity_TEExpression
    IN CreateBotAtomicity_TEExpression!expression
----

_trace ==
    LET CreateBotAtomicity_TETrace == INSTANCE CreateBotAtomicity_TETrace
    IN CreateBotAtomicity_TETrace!trace
----

_inv ==
    ~(
        TLCGet("level") = Len(_TETrace)
        /\
        db_has_invalid = (TRUE)
        /\
        creator_pc = ("wrote")
        /\
        existing_bot_alive = (TRUE)
        /\
        existing_bot_intact = (FALSE)
        /\
        reader_saw_invalid = (FALSE)
    )
----

_init ==
    /\ existing_bot_intact = _TETrace[1].existing_bot_intact
    /\ db_has_invalid = _TETrace[1].db_has_invalid
    /\ existing_bot_alive = _TETrace[1].existing_bot_alive
    /\ reader_saw_invalid = _TETrace[1].reader_saw_invalid
    /\ creator_pc = _TETrace[1].creator_pc
----

_next ==
    /\ \E i,j \in DOMAIN _TETrace:
        /\ \/ /\ j = i + 1
              /\ i = TLCGet("level")
        /\ existing_bot_intact  = _TETrace[i].existing_bot_intact
        /\ existing_bot_intact' = _TETrace[j].existing_bot_intact
        /\ db_has_invalid  = _TETrace[i].db_has_invalid
        /\ db_has_invalid' = _TETrace[j].db_has_invalid
        /\ existing_bot_alive  = _TETrace[i].existing_bot_alive
        /\ existing_bot_alive' = _TETrace[j].existing_bot_alive
        /\ reader_saw_invalid  = _TETrace[i].reader_saw_invalid
        /\ reader_saw_invalid' = _TETrace[j].reader_saw_invalid
        /\ creator_pc  = _TETrace[i].creator_pc
        /\ creator_pc' = _TETrace[j].creator_pc

\* Uncomment the ASSUME below to write the states of the error trace
\* to the given file in Json format. Note that you can pass any tuple
\* to `JsonSerialize`. For example, a sub-sequence of _TETrace.
    \* ASSUME
    \*     LET J == INSTANCE Json
    \*         IN J!JsonSerialize("CreateBotAtomicity_TTrace_1798188379.json", _TETrace)

=============================================================================

 Note that you can extract this module `CreateBotAtomicity_TEExpression`
  to a dedicated file to reuse `expression` (the module in the 
  dedicated `CreateBotAtomicity_TEExpression.tla` file takes precedence 
  over the module `CreateBotAtomicity_TEExpression` below).

---- MODULE CreateBotAtomicity_TEExpression ----
EXTENDS Sequences, TLCExt, Toolbox, Naturals, TLC, CreateBotAtomicity

expression == 
    [
        \* To hide variables of the `CreateBotAtomicity` spec from the error trace,
        \* remove the variables below.  The trace will be written in the order
        \* of the fields of this record.
        existing_bot_intact |-> existing_bot_intact
        ,db_has_invalid |-> db_has_invalid
        ,existing_bot_alive |-> existing_bot_alive
        ,reader_saw_invalid |-> reader_saw_invalid
        ,creator_pc |-> creator_pc
        
        \* Put additional constant-, state-, and action-level expressions here:
        \* ,_stateNumber |-> _TEPosition
        \* ,_existing_bot_intactUnchanged |-> existing_bot_intact = existing_bot_intact'
        
        \* Format the `existing_bot_intact` variable as Json value.
        \* ,_existing_bot_intactJson |->
        \*     LET J == INSTANCE Json
        \*     IN J!ToJson(existing_bot_intact)
        
        \* Lastly, you may build expressions over arbitrary sets of states by
        \* leveraging the _TETrace operator.  For example, this is how to
        \* count the number of times a spec variable changed up to the current
        \* state in the trace.
        \* ,_existing_bot_intactModCount |->
        \*     LET F[s \in DOMAIN _TETrace] ==
        \*         IF s = 1 THEN 0
        \*         ELSE IF _TETrace[s].existing_bot_intact # _TETrace[s-1].existing_bot_intact
        \*             THEN 1 + F[s-1] ELSE F[s-1]
        \*     IN F[_TEPosition - 1]
    ]

=============================================================================



Parsing and semantic processing can take forever if the trace below is long.
 In this case, it is advised to uncomment the module below to deserialize the
 trace from a generated binary file.

\*
\*---- MODULE CreateBotAtomicity_TETrace ----
\*EXTENDS IOUtils, TLC, CreateBotAtomicity
\*
\*trace == IODeserialize("CreateBotAtomicity_TTrace_1798188379.bin", TRUE)
\*
\*=============================================================================
\*

---- MODULE CreateBotAtomicity_TETrace ----
EXTENDS TLC, CreateBotAtomicity

trace == 
    <<
    ([db_has_invalid |-> FALSE,creator_pc |-> "idle",existing_bot_alive |-> TRUE,existing_bot_intact |-> TRUE,reader_saw_invalid |-> FALSE]),
    ([db_has_invalid |-> TRUE,creator_pc |-> "wrote",existing_bot_alive |-> TRUE,existing_bot_intact |-> FALSE,reader_saw_invalid |-> FALSE])
    >>
----


=============================================================================

---- CONFIG CreateBotAtomicity_TTrace_1798188379 ----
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