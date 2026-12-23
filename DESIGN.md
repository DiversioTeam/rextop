# The design

rextop answers three questions: is this machine OK, what is it holding that it no
longer needs, and what would I lose? Everything on screen serves one of them.

The rules live in code. `crates/look` is the only crate that draws. The rest of the
program hands it facts, so it can't pick a color, a place, a key or an order.

| Rule | What enforces it |
| --- | --- |
| Green is likely finished, amber is can't tell, blue is in use. Red is out of memory, nothing else | Colors are private to `paint.rs`; tests for red, one color per line and the exact palette |
| Color is never the only sign | Test: every state is also a word. `NO_COLOR` works |
| Readable on dark and light backgrounds | Test: contrast of at least 4.5 |
| No boxes, dividers or checkboxes. Space separates | Test: a short list of allowed characters |
| A row is a name, a size, a bar and at most 24 characters | `Name`, `Why` and `Fact` have limits; `words!` stops the build |
| Plain words. No jargon and no "safe to delete" | `words!` stops the build |
| Never claim more than we know | "Likely finished" and "in use" can't be built without a reason, or "can't tell" without the unknown |
| Grouped by evidence, then size | `Facts::new` sorts; the app can't |
| An old reading makes no claims | Test: no numbers, no colors in the bar and no clean-up |
| Old facts say how old they are | Test: the age grows by the wall clock, also after a laptop slept |
| A machine keeps its line, whichever is on screen | Test: every machine on screen in turn |
| Numbers move when memory does | Test: small changes of free memory are not shown |
| One machine needs no list of machines | Test: the header is the one without others |
| No key reaches a machine you just left | Test: keys typed while switching do nothing |
| It only looks | `Ask` has no "stop" and no "delete" |
| Six keys on the main screen | The array has six places |
| Works from 38 by 20 up | Test: every page at 12 sizes |
| It looks exactly as approved | Golden files with every character and color |

## Changing the look

1. Change `crates/look` and run `local-ci run`. The golden test shows old and new.
2. Show both to the owner. Only after a yes, run
   `REXTOP_APPROVE_LOOK=1 cargo test` and commit the golden files with the change.
3. A new rule gets a row above and something that enforces it.
