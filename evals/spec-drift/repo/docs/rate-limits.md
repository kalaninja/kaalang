# Rate limits

A tenant holds up to 5 tokens and starts with all of them. Each request takes
one token and is refused when none is left. One token returns every 2 ticks.
