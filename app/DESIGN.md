# The look of Headroom

Calm like a printed page, precise like a tool. Black ink on warm paper, white cards for each subject, real app icons, and one
colour for each part of the laptop. No gradients, no glow, no scores, no pictures only for decoration.

A test compares the first table with `crates/headroom/ui/tokens.slint`, so the two cannot drift apart. Another test makes sure
that no screen uses a colour or a size of its own.

## Tokens (the only values allowed; no loose numbers in screens)
### Colour
| Role | Paper | Ink | Classic | Pulse |
|---|---|---|---|---|
| canvas | #F6F5F1 | #100F0E | #FFFFFF | #0B0F12 |
| surface | #FFFFFF | #1F1E1B | #FFFFFF | #12181C |
| text | #171512 | #EDEAE4 | #000000 | #ECF2F4 |
| text-2 | #55514A | #B5B0A7 | #000000 | #A9B6BB |
| text-3 (small labels) | #6B665E | #99948B | #000000 | #8A999F |
| rule (decoration only) | #DCD8CD | #383531 | #000000 | #222B30 |
| control border | #8A857C | #716C64 | #000000 | #66757C |
| accent (buttons, links, focus, chart focus) | #1460D2 | #82B1FF | #000000 | #5FE3C0 |
| on-accent | #FFFFFF | #0B1420 | #FFFFFF | #06130F |
| good | #1F6B3A | #7BC796 | #000000 | #7BD88F |
| warning | #855000 | #E2B45C | #000000 | #F2B84B |
| danger | #B3261E | #FF8A80 | #000000 | #FF7B72 |
Status is always word plus shape, never colour alone. Text keeps a contrast of 4.5:1, borders and icons 3:1.

### Colour of each part and each line
The same colour everywhere: picture, bar, line and dot. With an own accent or in a plain look all of them are the accent.
| What | Light looks | Dark looks |
|---|---|---|
| memory | accent | accent |
| processor | #C2500A | #FFA36B |
| storage | #6A4FCB | #BBA6FF |
| battery | #26763C | #7BC796 |
| network, down | #0B7668 | #5CCDBB |
| heat, messages, up | #9A5B00 | #F2A13C |
| graphics, look | #B0306A | #F58BB8 |
| speed, reading | #1B6E9E | #6FC3F2 |
| power | #746600 | #D9CB4E |
- Switched on is green (good). Deleting is red: light red with red words for one thing, full red for everything.
- Never two lines of similar colour in one graph. Two lines always have a legend.
