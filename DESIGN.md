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
| A tab keeps its number for as long as it is open: wherever its tile moves, in sight or not, and whatever the owner scrolls to or presses. The number of a tab that closed rests for half a minute | Tests: a tab that starts to ask, a tab that closes, a tab out of sight ten minutes later, forty steps of scrolling at 12 sizes, one number pressed after another |
| A key never reaches another tab than the one that was read. A borrowed number, and `g` or `enter` after the cursor's tab closed, first say which tab they mean now. No time limit ends that question, a key answers it only after it was on screen, nothing Rex says can cover it, and it is taken back when its key no longer means its tab | Tests: a borrowed number, a tab that closes, an hour later, the same key twice at once, an answer from Rex in between, the number changing hands |
| A figure says what it is a part of. Sizes in one unit; every group with its total and a bar on one scale; the first line with what all tabs hold and which tab holds the most. No row and no tile is spent on it: seven tiles at 80 by 24, three at 38 by 20 | Test: `a_size_says_what_it_is_a_part_of` |
| Processor use is a part of the machine's cores, never a bare figure, and a tile says it only when it is news | Test: `processor_use_is_said_as_a_part_of_the_machine_and_only_when_it_is_news` |
| `m` lists the tabs by memory in the main screen's row: one column, one scale. It opens on its first row, so `m` and `g` reach the tab that holds the most. A number is the tab's name, not its place, so no number changes. Rows stay put while sizes tremble. Not measured is last and has no figure. A row on the wrong account still says in words what its agent does | Tests: `m_lists_the_tabs_by_memory_and_changes_no_number`, `the_list_by_memory_fits_a_phone_and_keeps_still` |
| Never more than six keys on the last line of the tabs and of the list, and no key is a secret: `m` is named among the keys or on a line above them at every size | Tests: `never_more_than_six_keys_are_named`, `a_size_says_what_it_is_a_part_of` |
| In the list, somebody who waits says so in words before a wrong account does, and a question leaves with its tab | Tests: `a_tab_that_waits_on_the_wrong_account_says_both_in_the_list`, `a_question_in_the_list_leaves_with_its_tab` |
| A tab that rests still says what it left running. "Almost idle" only for what rounds to nothing | Test: `a_tab_that_rests_still_says_what_it_left_running` |
| A key is as old as when it was typed: the wait for the screen and the wait behind another key are one wait | Test: `a_key_is_as_old_as_when_it_was_typed` |
| A key for a tab that was typed at another screen does nothing at all, not even move the cursor the next `g` would go by | Test through the loop: an old `2` and a fresh `g` go to the tab that was under the cursor |
| The tab named as the largest is the same one on the first line, above the keys and on the first row of the list | Test: `the_largest_tab_is_the_same_one_everywhere` |
| The wrong account is never given up for a figure. A row of the list without room for it keeps what its agent does, and the line above the keys says the rest | Test: `the_wrong_account_is_never_given_up_for_a_figure` |
| No question is left when Rex says there are no tabs | Test: `no_question_is_left_when_the_last_tab_closed` |
| The keys promise only numbers that can be read on screen, run by run ("6 8-9"), and never leave off the way out | Test: `the_keys_promise_only_numbers_that_can_be_read` |
| A tab without a number says how to get into it, and what is said under the list stands apart from its rows | Test: `a_tab_without_a_number_says_how_to_get_into_it` |
| A key for a tab that is not pressed leaves no question that was not its own. A question counts time from when keys were typed, and is still owed after a key while Rex was silent | Tests: `a_dropped_key_leaves_no_question_that_was_not_its_own`, `a_question_counts_time_from_when_keys_were_typed`, `a_question_is_still_owed_after_a_key_while_rex_was_silent` |
| One answer without tabs changes no number. The first row of the list is the tab the first line names. The list keeps a processor figure however narrow | Tests: `one_answer_without_tabs_changes_no_number`, `the_first_row_of_the_list_is_the_tab_the_first_line_names`, `the_list_keeps_a_processor_figure_however_narrow` |
| A key from an older screen takes back no promise a newer screen made, and an answer from Rex that comes too late breaks none: it is said as slow | Tests: `a_key_moves_the_promised_app_or_nothing`, `a_broken_promise_is_dropped_at_once_and_not_given_to_the_next_app` |
| No bars on tiles: a grid has no common edge to compare them from | The owner's review of 2026-12-25 and three models, twice; on the checklist |
| `g` goes only to a tab the cursor was drawn on, or whose page was on screen. Keys can arrive faster than the screen is drawn | Test: an arrow and `g` together, by way of a page that was never drawn, a `w` that finds nothing and `g` |
| A question is answered only after it was on screen long enough to read, by a press that is no repeat of a held key. It is owed that answer whatever made the key ask, and asking again early does not start the wait afresh | Test: the same key again at once, held for four seconds, every half second, across the end of the half minute, and for `g` |
| A key acts only on the screen that was there when it was typed: not one typed while a drawing changed what it means, with a new terminal size, or more than half a second ago | Test through the loop: a key alone, with a resize, and a second old |
| A number that meant another tab before asks first, for half a minute from when it changed hands | Test: a number resting, then given to another tab |
| When Rex gives no answer, nothing counts as closed, no tab counts as seen under the cursor, and the keys mean what the last tiles said | Test: the tiles and a tab's page without tabs, then with them again; an arrow before the silent screen and `g` after it |
| The keys name all four arrows where tiles stand side by side | Test: 66 by 30 and 44 by 40 |
| `w` picks the next tab on the wrong account, also out of sight or in a closed group, and never goes there. The line that counts what is out of sight names the key | Test: at 12 sizes |
| Somebody on screen who waits has a number, unless nine others who wait hold them all | Test: all nine taken, a quiet agent starts to ask |
| `w` says what to press next, and never says all is well where an account could not be read. Unknown is not zero | Test: the words after `w` |
| A key that goes to a tab says "Going to" and the name before Rex answers. `enter` never goes to a tab: one too many would answer the agent | Tests: the note after a number; `enter` on a tab's page |
| One tab at a time. Of the keys that wait for Rex the last one decides. Each wait is at most half a second: for the screen, behind another key, and for Rex to say which app is here. Rex then has one second to move the app | Tests in `run.rs`: a slow answer and quick ones, for both asks of the tiles; the limit Rex is given is eyes-only |
| A key does what the keys on screen said when it was pressed. "Go to tab" moves the app that was promised and nothing in its place, also when newer facts arrive with the key, the promise changed meanwhile, another app took its place, or Rex was slow to say which app is here. Every promise has a number that the key carries, and a broken promise is not given to the next app before the keys were drawn again. No other machine can ask for it | `Ask::GoIn`; tests: a key pressed on one screen with the facts of the next and the number it carries, `route()` and `Keys::of()` in `collect.rs`, `keep()` and the promise's numbers in `command.rs`, what another machine can send |
| Feedback gives its line back after six seconds, also when nothing else happens. Where a line is free it covers nothing | Tests: the line before, with and after a note; when the screen is due again; the loop itself with one note and no news |
| A screen that is cut off takes no key to a tab, on the tiles or on a tab's page. A key typed with a new size waits until the screen was drawn at that size | Tests: 38 by 10 and 37 by 20; the wait is eyes-only |
| On a tile the model outlasts the name of the agent, and a request from this minute says "now" | Test |
| A question that is cut gets its second line where that closes no group and moves no tab off the screen | Test: 100 by 30 and 80 by 24 |
| Tabs without an agent never trade places over a few megabytes: they change order only when one is bigger by more than a fifth than a tab that stands before it, and then by size. No size stays wrong to keep them still | Test: through what the loop calls, with sizes that tremble, settle, cross, and grow a little more from tab to tab |
| Two tabs never trade places only because time passed | Test in `tabs.rs`: two agents twenty seconds apart |
| The keys promise only what Rex can do from here: "go to tab" inside Rex, "show in Rex" from any other terminal | The app tells `look` whether it can; test at 12 sizes |
| Text from agents and tab names can't draw or beep | `Title` and `Heard` clean and cut it; test |

## Changing the look

1. Change `crates/look` and run `local-ci run`. The golden test shows old and new.
2. Show both to the owner. Only after a yes, run
   `REXTOP_APPROVE_LOOK=1 cargo test` and commit the golden files with the change.
3. A new rule gets a row above and something that enforces it.
