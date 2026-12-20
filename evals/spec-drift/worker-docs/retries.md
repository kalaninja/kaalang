# Retries and pauses

A '1' completes the attempted job. A '0' fails the attempt: the job is ready
again 2 ticks after its first failure or 4 after its second, and its third
failure drops it.

After every pair of consecutive failed attempts the worker pauses attempts for
the next two ticks and clears the failure streak. A success also clears the
streak.
