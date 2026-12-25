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

## The tabs

`rextop tabs` answers one more question: which agent is waiting for me, and what is
every other one doing? It has its own rules on top of the ones above.

| Rule | What enforces it |
| --- | --- |
| Whoever has the next move comes first: needs you, finished, working, quiet, then tabs without an agent | `Board::new` sorts; test for the order |
| Within a group, the longest wait or the newest news first. An unknown time comes last and is never shown as a number | `Board::new` sorts; `minutes` is optional |
| A tile is a shade and an edge, never a line around it. Tiles never touch | Test: the allowed characters, and space beside and below every tile |
| On a tile amber needs you, green is finished, blue is working. Red is still only memory | Test: every line at every size |
| A tile says the agent's own words. Only an error is named, because the group already says the rest | `tile()` in `grid.rs`; golden files |
| An account that isn't the one the folder was set up for says so in words | Test at five widths |
| No account, model or size is shown that isn't known. A tab where nothing runs has no size | The fields are optional; test for 0 MB |
| Groups without news close when there is no room, and enter opens them | Test |
| A row of tiles is never without the name of its group | Test: thirty steps down at 12 sizes |
| The cursor stays on its tab when tabs come and go. An open page never becomes another tab's page | Test |
| A group never closes under the cursor, so a key never reaches another tab than the one it was meant for | Test |
| What is off the screen is said, above and below. An agent on the wrong account is named first, also in a closed group and when it isn't the first agent of its tab | `further()` in `grid.rs`; tests |
| A question that doesn't fit keeps both ends, and goes on to a second line where a tile has one to spare | `both_ends()`; test |
| What an agent says shows right away, and the screen still costs under 1% of one core | The collector wakes on what Rex sends and reads the programs every 15 seconds; speed test with 400 tabs |
| Nine tabs on screen carry a number, and that key goes to that tab. The keys name the numbers that are there, before anything else, and say how to reach the other tabs | Tests: every number at 12 sizes; the keys at 12 sizes |
| A tab keeps its number wherever its tile moves. The number of a tab that left by itself rests for half a minute, and still reaches that tab while it is only out of sight | Tests: a tab that starts to ask, a tab that closes, a tab that drops out of sight |
| A key never reaches another tab than the one that was read. A borrowed number, and `g` or `enter` after the cursor's tab closed, first say which tab they mean now. No time limit ends that question, and a key answers it only after it was on screen | Tests: a borrowed number, a tab that closes, an hour later, the same key twice at once |
| `w` picks the next tab on the wrong account, also out of sight or in a closed group, and never goes there. The line that counts what is out of sight names the key | Test: at 12 sizes |
| Somebody who waits always has a number | Test: all nine taken, a quiet agent starts to ask |
| A key that goes to a tab says "Going to" and the name before Rex answers. `enter` never goes to a tab: one too many would answer the agent | Tests: the note after a number; `enter` on a tab's page |
| One tab at a time, the last key wins, and a key older than a second is dropped | Tests in `run.rs`: a slow answer and quick ones |
| A key moves only the app the keys promised. Nothing else is moved in its place, and a viewer on another machine never moves an app here | `promised()` in `command.rs`; `go()` in `collect.rs` |
| Feedback gives its line back after six seconds, so "more below" and a wrong account are never hidden for long | Test: the line before, with and after a note |
| A screen that is cut off takes no key to a tab | Test: 38 by 10 |
| Two tabs never trade places only because time passed | Test in `tabs.rs`: two agents twenty seconds apart |
| The keys promise only what Rex can do from here: "go to tab" inside Rex, "show in Rex" from any other terminal | The app tells `look` whether it can; test at 12 sizes |
| Text from agents and tab names can't draw or beep | `Title` and `Heard` clean and cut it; test |

## Changing the look

1. Change `crates/look` and run `local-ci run`. The golden test shows old and new.
2. Show both to the owner. Only after a yes, run
   `REXTOP_APPROVE_LOOK=1 cargo test` and commit the golden files with the change.
3. A new rule gets a row above and something that enforces it.
