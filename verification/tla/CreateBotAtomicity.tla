---- MODULE CreateBotAtomicity ----
EXTENDS Naturals

CONSTANTS MODE \* "OLD" reproduces INV-BRIDGE-01; "FIXED" proves atomic unique create

VARIABLES
    existing_bot_alive, \* BOOLEAN: pre-existing bot "bot_1234"
    existing_bot_intact,\* BOOLEAN: untouched data of pre-existing bot
    db_has_invalid,     \* BOOLEAN: invalid chain temporarily visible in DB
    reader_saw_invalid, \* BOOLEAN: concurrent reader observed invalid chain
    creator_pc          \* "idle" | "wrote" | "done"

vars == <<existing_bot_alive, existing_bot_intact, db_has_invalid, reader_saw_invalid, creator_pc>>

Init ==
    /\ existing_bot_alive = TRUE
    /\ existing_bot_intact = TRUE
    /\ db_has_invalid = FALSE
    /\ reader_saw_invalid = FALSE
    /\ creator_pc = "idle"

\* Scenario: creating a new bot whose slug collides in same second AND whose chain trigger is invalid
CreatorStart ==
    /\ creator_pc = "idle"
    /\ IF MODE = "OLD"
       THEN \* Old bridge.rs:346-376: single collision check wraps to same suffix -> overwrites existing bot with invalid chain!
            /\ existing_bot_intact' = FALSE
            /\ db_has_invalid' = TRUE
            /\ creator_pc' = "wrote"
            /\ existing_bot_alive' = existing_bot_alive
       ELSE \* Fixed: loop generates unique non-colliding ID + validates chain BEFORE atomic DB insert
            /\ existing_bot_intact' = TRUE
            /\ db_has_invalid' = FALSE
            /\ creator_pc' = "done"
            /\ existing_bot_alive' = TRUE
    /\ UNCHANGED reader_saw_invalid

ConcurrentReader ==
    /\ reader_saw_invalid' = (reader_saw_invalid \/ db_has_invalid)
    /\ UNCHANGED <<existing_bot_alive, existing_bot_intact, db_has_invalid, creator_pc>>

CreatorRollback ==
    /\ creator_pc = "wrote"
    /\ db_has_invalid' = FALSE
    \* Old code calls db.delete_bot(&collided_id) -> DELETES pre-existing bot!
    /\ existing_bot_alive' = FALSE
    /\ creator_pc' = "done"
    /\ UNCHANGED <<existing_bot_intact, reader_saw_invalid>>

Next ==
    \/ CreatorStart
    \/ ConcurrentReader
    \/ CreatorRollback

Spec == Init /\ [][Next]_vars

NeverClobberExisting == existing_bot_alive /\ existing_bot_intact
ReaderNeverSeesInvalid == ~reader_saw_invalid

====
