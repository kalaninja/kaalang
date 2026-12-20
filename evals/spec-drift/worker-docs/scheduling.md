# Scheduling

The worker replays the signal string for exactly 12 ticks starting at tick 0,
one character per tick, starting the string again when it runs out. An empty
string runs no ticks.

At the start of every tick, even while paused, all expired jobs are removed. A
job expires at its birth plus its lifetime.

Lane 0 submits a job at ticks 0, 3, 6, … with lifetime 9, and lane 1 at ticks 1,
5, 9, … with lifetime 8, in lane order.

Unless paused, the worker attempts one ready job per tick, if any. It chooses
the earliest expiry, then the fewest prior failures, the earliest birth and the
lowest lane. A new job is ready at once. Signals on ticks without an attempt are
ignored.
