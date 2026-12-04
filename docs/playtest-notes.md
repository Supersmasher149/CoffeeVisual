# Playtest notes

What people said while playing, in their own words, and what was done about it.

## 2026-12-03: first hand playtest, by the person

Handwritten, transcribed word for word:

> Lots of waiting
> \- does skip need to be emphasized
> \- speed controls
>
> controls not explained.
> \- where it's suppose to go
>
> drop zone confusing
> \- either not intuitive or explained well enough
>
> should be able to drag & drop stuff

| Note | Status |
| --- | --- |
| Lots of waiting | Done in "Less waiting, clear skip and speed" (below) |
| does skip need to be emphasized | Done in the same task |
| speed controls | Done in the same task |
| controls not explained. where it's suppose to go | Being clarified; not part of that task |
| drop zone confusing, either not intuitive or explained well enough | Being clarified; not part of that task |
| should be able to drag & drop stuff | Being clarified; not part of that task |

### The waits, measured

Wall-clock seconds at the default 3x and 3,000 beans, from the real app (`COFFEEVISUAL_WAIT_SHOTS`):

| Stretch the player can only watch | Before | Now |
| --- | --- | --- |
| Preheat | 24.0 | 2.2 |
| Charge | 24.0 | 5.3 |
| **Preheat and charge, unbroken** | **48.0** | **7.5** |
| Roast (steerable; not a wait) | 180 | 180 |
| Drop | 24.0 | 4.4 |
| Cooling | 56.0 | 2.0 |
| Fly-over to the Bench (any key lands it) | 1.5 | 1.5 |
| **Drop to the Bench, unbroken** | **81.5** | **7.9** |

The other short ones are unchanged: each fly-over 1.5 s (any key lands it), the carry from Buy 1.2 s (any key skips), the Bench's weighing 1.5 s (a second press skips) and the second before the result card takes keys.

### What was done

- **Waits.** In the game only the roast runs at the game speed. The other phases play their whole choreography in the seconds above, at every game speed. Only the clock is faster: the beans and motors still move in real time, so nothing about the physics changes, and those lengths are what real gravity needs (the hopper needs about 4.5 s to run empty at 1,000 beans, the pour lets out about 830 beans a second). The settings row "Quick waits" turns it off. The demo is as it was.
- **Skip.** While anything can be skipped, a panel at the left says what is happening, how many seconds are left, and has a large button such as "Skip to charge", with its key (`Enter`).
- **Drop is not skip.** `Enter` used to do both. Now it never ends the roast: `D` (or the Drop button, or the discharge gate) does. A Skip press or a held `Enter` carrying over into the roast does nothing.
- **Speed.** Pause, 1x, 3x, 6x and 12x are buttons above the roast graph, the current one lit, with their keys (`.` `[` `]`).
- **First crack.** A player steering at 6x or 12x is slowed to 3x about 6 °C before first crack, once a roast; their speed comes back after the drop unless they picked another. It is a settings row ("Slow at 1st crack", on). Auto roasts are not slowed: nobody has to act, and it would only be more waiting.
