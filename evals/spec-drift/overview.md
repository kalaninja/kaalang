# Overview

The worker at a glance:

- Runs 12 ticks per signal string.
- Lane 0: a job every 3 ticks, valid for 9 ticks. Lane 1: a job every 4 ticks
  from tick 1, valid for 8 ticks.
- Queue: no more than 4 pending jobs.
- Choice: earliest expiry first, then fewest failures.
- Retry: 2 ticks after the first failure, 4 after the second; the third failure
  is final.
- Pause: 2 ticks after two failures in a row.
- Targets: 5 completed jobs within a total latency of 15.
