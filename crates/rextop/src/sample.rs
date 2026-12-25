//! Invented data, until the real collectors exist.

use look::{Account, Board, Case, Doing, Facts, Heard, History, Id, Item, Machine, Memory, Other, State, Tile, Title, Worker, words};

fn items() -> Vec<Item> {
    vec![
        Item::new(
            Id(1),
            words!(Name, "Old screenshots"),
            3900,
            words!(Why, "untouched for 12h"),
            words!(Fact, "28 folders of pictures from test runs; They sit in memory, not on disk"),
            Case::likely_finished(
                words!(Fact, "Nothing has changed for 12 hours"),
                words!(Fact, "The pictures, for good"),
                words!(Fact, "Tests make new ones"),
            )
            .finished(words!(Fact, "No program has them open"))
            .unknown(words!(Fact, "Whether you want to compare old pictures")),
        ),
        Item::new(
            Id(2),
            words!(Name, "10 browser drivers"),
            700,
            words!(Why, "app gone, agent working"),
            words!(Fact, "Programs that steer a test browser, 70 MB each"),
            Case::likely_finished(
                words!(Fact, "The app they tested is gone"),
                words!(Fact, "Any test page they still hold open"),
                words!(Fact, "Platform core can run its test again"),
            )
            .finished(words!(Fact, "They have been running for 2 to 21 hours"))
            .needed(words!(Fact, "Platform core, which started them, is still working")),
        )
        .in_tab(words!(Name, "Platform core")),
        Item::new(
            Id(3),
            words!(Name, "Chrome"),
            9200,
            words!(Why, "largest page 2.4 GB"),
            words!(Fact, "The browser you share with your agents"),
            Case::cant_tell(
                words!(Fact, "When each page was last used"),
                words!(Fact, "Unsaved text in a closed page"),
                words!(Fact, "Reopen it from history"),
            )
            .needed(words!(Fact, "It holds your sign-ins")),
        ),
        Item::group(
            Id(4),
            words!(Name, "Temp files"),
            words!(Why, "last use unknown"),
            words!(Fact, "Files that programs left in memory"),
            Case::cant_tell(words!(Fact, "When they were last used"), words!(Fact, "Old test data"), words!(Fact, "Most are made again when needed")),
            vec![
                Item::new(
                    Id(5),
                    words!(Name, "api-tests"),
                    702,
                    words!(Why, "8,114 folders"),
                    words!(Fact, "Folders left by test runs"),
                    Case::cant_tell(words!(Fact, "When they were last used"), words!(Fact, "Old test data"), words!(Fact, "Run the tests again")),
                ),
                Item::new(
                    Id(6),
                    words!(Name, "Playwright"),
                    651,
                    words!(Why, "last use unknown"),
                    words!(Fact, "Files from browser tests"),
                    Case::cant_tell(words!(Fact, "When they were last used"), words!(Fact, "Old recordings"), words!(Fact, "Run the tests again")),
                ),
                Item::new(
                    Id(7),
                    words!(Name, "Not identified"),
                    298,
                    words!(Why, "many small files"),
                    words!(Fact, "Many small files"),
                    Case::cant_tell(words!(Fact, "What made them"), words!(Fact, "Not known"), words!(Fact, "Not known")),
                ),
                Item::new(
                    Id(8),
                    words!(Name, "Node cache"),
                    249,
                    words!(Why, "last use unknown"),
                    words!(Fact, "Compiled code that makes Node start faster"),
                    Case::cant_tell(words!(Fact, "When it was last used"), words!(Fact, "The next start is slower"), words!(Fact, "Made again by itself")),
                ),
            ],
        ),
        Item::group(
            Id(9),
            words!(Name, "6 quiet agents"),
            words!(Why, "quiet for 9h to 35h"),
            words!(Fact, "Agents that have done nothing for a while"),
            Case::cant_tell(words!(Fact, "Whether you still want it"), words!(Fact, "Anything typed but not sent"), words!(Fact, "Each one can be resumed"))
                .finished(words!(Fact, "Four said they were done"))
                .needed(words!(Fact, "Two never said they were done")),
            vec![
                Item::new(
                    Id(10),
                    words!(Name, "Polls"),
                    400,
                    words!(Why, "done, 9h"),
                    words!(Fact, "An agent in the tab 'Polls'"),
                    Case::cant_tell(
                        words!(Fact, "Whether you still want to continue it"),
                        words!(Fact, "Anything typed but not sent"),
                        words!(Fact, "Resume the session in a new tab"),
                    )
                    .finished(words!(Fact, "It said it was done")),
                )
                .in_tab(words!(Name, "Polls")),
                Item::new(
                    Id(11),
                    words!(Name, "File drops"),
                    307,
                    words!(Why, "done, 33h"),
                    words!(Fact, "An agent in the tab 'File drops'"),
                    Case::cant_tell(
                        words!(Fact, "Whether you still want to continue it"),
                        words!(Fact, "Anything typed but not sent"),
                        words!(Fact, "Resume the session in a new tab"),
                    )
                    .finished(words!(Fact, "It said it was done")),
                )
                .in_tab(words!(Name, "File drops")),
                Item::new(
                    Id(12),
                    words!(Name, "Card receipts"),
                    294,
                    words!(Why, "quiet, 33h"),
                    words!(Fact, "An agent in the tab 'Card receipts'"),
                    Case::cant_tell(
                        words!(Fact, "Whether you still want to continue it"),
                        words!(Fact, "Anything typed but not sent"),
                        words!(Fact, "Resume the session in a new tab"),
                    )
                    .needed(words!(Fact, "It never said it was done")),
                )
                .in_tab(words!(Name, "Card receipts")),
                Item::new(
                    Id(13),
                    words!(Name, "Compliance"),
                    275,
                    words!(Why, "quiet, 35h"),
                    words!(Fact, "An agent in the tab 'Compliance'"),
                    Case::cant_tell(
                        words!(Fact, "Whether you still want to continue it"),
                        words!(Fact, "Anything typed but not sent"),
                        words!(Fact, "Resume the session in a new tab"),
                    )
                    .needed(words!(Fact, "It never said it was done")),
                )
                .in_tab(words!(Name, "Compliance")),
                Item::new(
                    Id(14),
                    words!(Name, "Search pages"),
                    231,
                    words!(Why, "done, 20h"),
                    words!(Fact, "An agent in the tab 'Search pages'"),
                    Case::cant_tell(
                        words!(Fact, "Whether you still want to continue it"),
                        words!(Fact, "Anything typed but not sent"),
                        words!(Fact, "Resume the session in a new tab"),
                    )
                    .finished(words!(Fact, "It said it was done")),
                )
                .in_tab(words!(Name, "Search pages")),
                Item::new(
                    Id(15),
                    words!(Name, "Garden app"),
                    210,
                    words!(Why, "done, 22h"),
                    words!(Fact, "An agent in the tab 'Garden app'"),
                    Case::cant_tell(
                        words!(Fact, "Whether you still want to continue it"),
                        words!(Fact, "Anything typed but not sent"),
                        words!(Fact, "Resume the session in a new tab"),
                    )
                    .finished(words!(Fact, "It said it was done")),
                )
                .in_tab(words!(Name, "Garden app")),
            ],
        ),
        Item::group(
            Id(16),
            words!(Name, "3 test servers"),
            words!(Why, "nobody connected now"),
            words!(Fact, "Servers that agents started and left running"),
            Case::cant_tell(words!(Fact, "Whether you still want it"), words!(Fact, "They stop"), words!(Fact, "The agent can start them again"))
                .finished(words!(Fact, "Nobody is connected right now"))
                .needed(words!(Fact, "The agent that started them is still working")),
            vec![
                Item::new(
                    Id(17),
                    words!(Name, "Web, port 3100"),
                    100,
                    words!(Why, "no connections"),
                    words!(Fact, "A site preview"),
                    Case::cant_tell(
                        words!(Fact, "Whether you still want it"),
                        words!(Fact, "The preview stops"),
                        words!(Fact, "Events site can start it again"),
                    )
                    .finished(words!(Fact, "Nobody is connected"))
                    .needed(words!(Fact, "Events site is still working")),
                )
                .in_tab(words!(Name, "Events site")),
                Item::new(
                    Id(18),
                    words!(Name, "Web, port 3101"),
                    100,
                    words!(Why, "no connections"),
                    words!(Fact, "A site preview"),
                    Case::cant_tell(
                        words!(Fact, "Whether you still want it"),
                        words!(Fact, "The preview stops"),
                        words!(Fact, "Events site can start it again"),
                    )
                    .finished(words!(Fact, "Nobody is connected"))
                    .needed(words!(Fact, "Events site is still working")),
                )
                .in_tab(words!(Name, "Events site")),
                Item::new(
                    Id(19),
                    words!(Name, "Database 54329"),
                    52,
                    words!(Why, "last use unknown"),
                    words!(Fact, "A test database"),
                    Case::cant_tell(
                        words!(Fact, "When it was last used"),
                        words!(Fact, "It stops; Its files stay"),
                        words!(Fact, "Start it again from its folder"),
                    )
                    .needed(words!(Fact, "Events site is still working")),
                )
                .in_tab(words!(Name, "Events site")),
            ],
        ),
        Item::group(
            Id(20),
            words!(Name, "8 agents"),
            words!(Why, "6 working, 1 needs you"),
            words!(Fact, "Agents you are using now"),
            Case::in_use(words!(Fact, "They are active or waiting for you"), words!(Fact, "Their current work"), words!(Fact, "Each one can be resumed")),
            vec![
                Item::new(
                    Id(21),
                    words!(Name, "Reviewer"),
                    2000,
                    words!(Why, "working"),
                    words!(Fact, "An agent in the tab 'Reviewer'"),
                    Case::in_use(
                        words!(Fact, "It is working now"),
                        words!(Fact, "The work it is doing right now"),
                        words!(Fact, "Resume the session in a new tab"),
                    )
                    .unknown(words!(Fact, "Whether you still want to continue it")),
                )
                .in_tab(words!(Name, "Reviewer")),
                Item::new(
                    Id(22),
                    words!(Name, "Events site"),
                    1600,
                    words!(Why, "working"),
                    words!(Fact, "An agent in the tab 'Events site'"),
                    Case::in_use(
                        words!(Fact, "It is working now"),
                        words!(Fact, "The work it is doing right now"),
                        words!(Fact, "Resume the session in a new tab"),
                    )
                    .unknown(words!(Fact, "Whether you still want to continue it")),
                )
                .in_tab(words!(Name, "Events site")),
                Item::new(
                    Id(23),
                    words!(Name, "Trip planning"),
                    682,
                    words!(Why, "needs your answer"),
                    words!(Fact, "An agent in the tab 'Trip planning'"),
                    Case::in_use(
                        words!(Fact, "It asked you a question 12 hours ago"),
                        words!(Fact, "Anything typed but not sent"),
                        words!(Fact, "Resume the session in a new tab"),
                    )
                    .unknown(words!(Fact, "Whether you still want to continue it")),
                )
                .in_tab(words!(Name, "Trip planning")),
                Item::new(
                    Id(24),
                    words!(Name, "Survey model"),
                    530,
                    words!(Why, "working"),
                    words!(Fact, "An agent in the tab 'Survey model'"),
                    Case::in_use(
                        words!(Fact, "It is working now"),
                        words!(Fact, "The work it is doing right now"),
                        words!(Fact, "Resume the session in a new tab"),
                    )
                    .unknown(words!(Fact, "Whether you still want to continue it")),
                )
                .in_tab(words!(Name, "Survey model")),
                Item::new(
                    Id(25),
                    words!(Name, "Slack thread"),
                    468,
                    words!(Why, "working"),
                    words!(Fact, "An agent in the tab 'Slack thread'"),
                    Case::in_use(
                        words!(Fact, "It is working now"),
                        words!(Fact, "The work it is doing right now"),
                        words!(Fact, "Resume the session in a new tab"),
                    )
                    .unknown(words!(Fact, "Whether you still want to continue it")),
                )
                .in_tab(words!(Name, "Slack thread")),
                Item::new(
                    Id(26),
                    words!(Name, "Platform core"),
                    379,
                    words!(Why, "working"),
                    words!(Fact, "An agent in the tab 'Platform core'"),
                    Case::in_use(
                        words!(Fact, "It is working now"),
                        words!(Fact, "The work it is doing right now"),
                        words!(Fact, "Resume the session in a new tab"),
                    )
                    .unknown(words!(Fact, "Whether you still want to continue it")),
                )
                .in_tab(words!(Name, "Platform core")),
                Item::new(
                    Id(27),
                    words!(Name, "Deploys"),
                    338,
                    words!(Why, "paused 38m ago"),
                    words!(Fact, "An agent in the tab 'Deploys'"),
                    Case::in_use(
                        words!(Fact, "It was active 38 minutes ago"),
                        words!(Fact, "Anything typed but not sent"),
                        words!(Fact, "Resume the session in a new tab"),
                    )
                    .unknown(words!(Fact, "Whether you still want to continue it")),
                )
                .in_tab(words!(Name, "Deploys")),
                Item::new(
                    Id(28),
                    words!(Name, "Site model"),
                    174,
                    words!(Why, "working"),
                    words!(Fact, "An agent in the tab 'Site model'"),
                    Case::in_use(
                        words!(Fact, "It is working now"),
                        words!(Fact, "The work it is doing right now"),
                        words!(Fact, "Resume the session in a new tab"),
                    )
                    .unknown(words!(Fact, "Whether you still want to continue it")),
                )
                .in_tab(words!(Name, "Site model")),
            ],
        ),
        Item::new(
            Id(29),
            words!(Name, "Agent scratch files"),
            2700,
            words!(Why, "open now"),
            words!(Fact, "Working files of running agents"),
            Case::in_use(words!(Fact, "Programs have them open"), words!(Fact, "Work in progress"), words!(Fact, "Not possible")),
        ),
        Item::new(
            Id(30),
            words!(Name, "New screenshots"),
            2300,
            words!(Why, "changed today"),
            words!(Fact, "17 newer folders"),
            Case::in_use(words!(Fact, "Changed in the last 12 hours"), words!(Fact, "Recent pictures"), words!(Fact, "Tests make new ones")),
        ),
        Item::new(
            Id(31),
            words!(Name, "Dev services"),
            2200,
            words!(Why, "running"),
            words!(Fact, "Your local apps and databases"),
            Case::in_use(words!(Fact, "Its services are running"), words!(Fact, "Running previews stop"), words!(Fact, "Start them again from your dev tools")),
        ),
        Item::new(
            Id(32),
            words!(Name, "Database 15999"),
            149,
            words!(Why, "used today"),
            words!(Fact, "A test database"),
            Case::in_use(words!(Fact, "It was used today"), words!(Fact, "It stops; Its files stay"), words!(Fact, "Start it again from its folder")),
        )
        .in_tab(words!(Name, "Survey model")),
    ]
}

fn studio() -> Other {
    let memory = Memory { total_mb: 48_000, free_mb: 21_000, waiting: false, minutes_old: 0 };
    Other { name: words!(Name, "studio"), state: State::Seen { memory, finished_mb: 1200 } }
}

fn silent() -> Other {
    Other { name: words!(Name, "attic"), state: State::Silent }
}

/// How many machines can be on screen.
pub const MACHINES: usize = 3;

/// The machines one after the other: a busy server, a Mac, and one that went to sleep.
#[must_use]
pub fn machine(at: usize) -> Facts {
    let atlas = facts();
    let asleep = Memory { total_mb: 32_000, free_mb: 9000, waiting: false, minutes_old: 190 };
    let harbor = Other { name: words!(Name, "harbor"), state: State::Seen { memory: asleep, finished_mb: 0 } };
    let (name, first) = (words!(Name, "atlas"), atlas.as_other(words!(Name, "atlas")));
    match at % MACHINES {
        0 => atlas.among(name, 0, vec![studio(), harbor, silent()]),
        1 => mac().among(words!(Name, "studio"), 1, vec![first, harbor, silent()]),
        _ => {
            let machine = Machine { name: words!(Name, "harbor"), memory: asleep, news: vec![], others: vec![] };
            Facts::new(machine, vec![], History { hours: 48, free_mb: vec![14_000, 13_000, 13_000, 11_000, 10_000, 9000], grew: vec![], returns: vec![] })
                .among(words!(Name, "harbor"), 2, vec![first, studio(), silent()])
        }
    }
}

fn mac() -> Facts {
    let machine = Machine {
        name: words!(Name, "studio"),
        memory: Memory { total_mb: 48_000, free_mb: 21_000, waiting: false, minutes_old: 0 },
        news: vec![words!(Fact, "Nothing is waiting for memory")],
        others: vec![],
    };
    let tests = Case::likely_finished(
        words!(Fact, "The tab that started it closed 5 hours ago"),
        words!(Fact, "The page it is showing"),
        words!(Fact, "The next test run opens a new one"),
    )
    .finished(words!(Fact, "Nobody is connected to it"));
    let quiet = Case::cant_tell(
        words!(Fact, "Whether you want to go on with it"),
        words!(Fact, "What is on its screen"),
        words!(Fact, "Its tab says how to resume it"),
    )
    .needed(words!(Fact, "It has not said that it is done"));
    let used = Case::in_use(words!(Fact, "It is working right now"), words!(Fact, "The work it is doing"), words!(Fact, "Resume it in its folder"));
    let items = vec![
        Item::new(Id(1), words!(Name, "Test browser"), 900, words!(Why, "its tab is gone"), words!(Fact, "A browser that a test run left open"), tests.clone()),
        Item::new(Id(2), words!(Name, "Preview server"), 300, words!(Why, "nobody connected"), words!(Fact, "A server for looking at a page"), tests),
        Item::new(Id(3), words!(Name, "Invoice import"), 640, words!(Why, "quiet for 26h"), words!(Fact, "A Claude agent in a Rex tab"), quiet)
            .in_tab(words!(Name, "Invoice import")),
        Item::new(Id(4), words!(Name, "Search page"), 1100, words!(Why, "working now"), words!(Fact, "A Codex agent in a Rex tab"), used)
            .in_tab(words!(Name, "Search page")),
    ];
    let history = History {
        hours: 24,
        free_mb: vec![30_000, 29_000, 29_000, 27_000, 26_000, 24_000, 25_000, 22_000, 21_000],
        grew: vec![(words!(Name, "Test browser"), 900)],
        returns: vec![(words!(Name, "Preview server"), words!(Why, "4 times this week"))],
    };
    Facts::new(machine, items, history)
}

/// A busy server and a quiet Mac.
#[must_use]
pub fn facts() -> Facts {
    let machine = Machine {
        name: words!(Name, "atlas"),
        memory: Memory { total_mb: 62_500, free_mb: 29_900, waiting: false, minutes_old: 0 },
        news: vec![words!(Fact, "Swap is full, no pressure"), words!(Fact, "Reviewer is using 444% CPU")],
        others: vec![studio(), silent()],
    };
    let history = History {
        hours: 36,
        free_mb: vec![
            44000, 44000, 43000, 43000, 41000, 42000, 40000, 38000, 38000, 39000, 36000, 35000, 36000, 34000, 33000, 33000, 31000, 32000, 30000, 30000,
        ],
        grew: vec![
            (words!(Name, "Old screenshots"), 3900),
            (words!(Name, "Chrome"), 3100),
            (words!(Name, "Agent scratch files"), 2200),
            (words!(Name, "Reviewer"), 1400),
        ],
        returns: vec![
            (words!(Name, "Screenshots"), words!(Why, "every test run")),
            (words!(Name, "Browser drivers"), words!(Why, "10 left behind")),
            (words!(Name, "api-tests"), words!(Why, "never cleaned up")),
        ],
    };
    Facts::new(machine, items(), history)
}

/// An agent in an invented tab.
fn worker(app: &str, doing: Doing, minutes: u64, says: &str, model: &str, folder: &str) -> Worker {
    let (model, effort) = model.split_once(' ').unwrap_or((model, ""));
    Worker {
        app: look::Name::fit(app),
        doing,
        minutes: Some(minutes),
        says: Heard::fit(says),
        helpers: 0,
        model: (!model.is_empty()).then(|| look::Name::fit(model)),
        effort: (!effort.is_empty()).then(|| look::Name::fit(effort)),
        account: None,
        folder: Heard::fit(folder),
    }
}

fn on(mut worker: Worker, label: &str) -> Worker {
    worker.account = Some(Account { label: look::Name::fit(label), checked: true, set_up_as: None });
    worker
}

/// How long the story of the invented tabs takes before it starts again.
const STORY: u64 = 60;

/// The tabs of a busy machine: every kind of tab, two accounts, and one agent that is signed in to the wrong one.
#[must_use]
pub fn board() -> Board {
    board_after(0)
}

/// The same tabs some seconds later. Agents ask, finish and go on as they would, and then it starts again.
#[must_use]
pub fn board_after(seconds: u64) -> Board {
    use Doing::{Asks, Failed, Finished, Quiet, Working};
    let now = seconds % STORY;
    let tab =
        |id: u64, name: &str, mb: u64, cpu: u32, programs: u32, workers: Vec<Worker>| Tile { id: Id(id), name: Title::fit(name), workers, mb, cpu, programs };
    let mut wrong = on(worker("Codex", Working, 6, "Reading 14 files", "gpt-9 high", "/work/shop-web"), "Personal");
    wrong.account = Some(Account { label: look::Name::fit("Personal"), checked: true, set_up_as: Some(look::Name::fit("Company")) });
    let mut helped = on(worker("Claude", Working, 41, "Running the test suite", "opus-9 high", "/work/shop-api"), "Company");
    helped.helpers = 2;
    let mut tiles = vec![
        tab(
            1,
            "Billing webhooks",
            1200,
            0,
            6,
            vec![on(worker("Claude", Asks, 12, "Allow: run the migration on staging", "opus-9 high", "/work/shop-api"), "Company")],
        ),
        tab(2, "Search reindex", 640, 0, 4, vec![on(worker("Codex", Asks, 3, "Allow: git push", "gpt-9", "/work/notes"), "Personal")]),
        tab(3, "Login page copy", 410, 0, 3, vec![on(worker("Claude", Failed, 125, "", "sonnet-9", "/work/shop-web"), "Company")]),
        tab(4, "Docs cleanup", 380, 0, 3, vec![on(worker("Claude", Finished, 8, "Rewrote the install guide", "sonnet-9", "/work/handbook"), "Company")]),
        tab(5, "Invoice export", 290, 0, 2, vec![on(worker("Pi", Finished, 25, "", "gpt-9", "/work/billing"), "Personal")]),
        tab(6, "Api rate limits", 2400, 180, 14, vec![helped]),
        tab(7, "Flaky test hunt", 1100, 96, 9, vec![wrong]),
        tab(
            8,
            "Schema review",
            900,
            4,
            5,
            vec![
                on(worker("Codex", Working, 19, "Comparing the two migrations", "gpt-9 high", "/work/shop-api"), "Company"),
                on(worker("Claude", Quiet, 240, "", "opus-9", "/work/shop-api"), "Company"),
            ],
        ),
        tab(9, "Trip planning", 610, 0, 3, vec![on(worker("Claude", Quiet, 660, "", "opus-9 high", "/home/notes"), "Personal")]),
        tab(10, "Release notes", 240, 0, 2, vec![on(worker("Claude", Quiet, 1740, "", "sonnet-9", "/work/handbook"), "Company")]),
        tab(11, "Old spike", 0, 0, 0, vec![worker("Antigravity", Quiet, 4320, "", "", "/work/spike")]),
        tab(12, "Payments refactor", 1900, 0, 8, vec![on(worker("Claude", Quiet, 2880, "", "opus-9", "/work/billing"), "Company")]),
        tab(13, "Design tokens", 330, 0, 2, vec![on(worker("Codex", Quiet, 5760, "", "gpt-9", "/work/shop-web"), "Personal")]),
        tab(14, "Development server", 2100, 12, 7, vec![]),
        tab(15, "Logs", 40, 0, 1, vec![]),
        tab(16, "Database console", 150, 0, 2, vec![]),
        tab(17, "Scratch", 5, 0, 1, vec![]),
    ];
    // Which tab, from which second, and what its first agent does from then on.
    let story: [(u64, u64, Doing, &str, u32); 4] = [
        (6, 8, Asks, "Allow: push the branch to origin", 0),
        (2, 16, Working, "Pushing the branch", 35),
        (8, 26, Finished, "The second migration drops a column that is still read", 0),
        (9, 36, Working, "Comparing three itineraries", 60),
    ];
    for (id, from, doing, says, cpu) in story {
        let Some(tile) = tiles.iter_mut().find(|tile| tile.id == Id(id)).filter(|_| now >= from) else { continue };
        tile.cpu = cpu;
        if let Some(agent) = tile.workers.first_mut() {
            (agent.doing, agent.minutes, agent.says, agent.helpers) = (doing, Some((now - from) / 60), Heard::fit(says), 0);
        }
    }
    Board::new(words!(Name, "atlas"), Memory { total_mb: 62_500, free_mb: 29_900, waiting: false, minutes_old: 0 }, Some(tiles)).cores(16)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tabs(seconds: u64) -> String {
        look::Grid::default().draw(&board_after(seconds), 100, 60).text()
    }

    #[test]
    fn the_invented_tabs_change_and_start_again() {
        let start = tabs(0);
        assert!(start.contains("Needs you  3") && start.contains("Working  3"), "{start}");
        // An agent asks, and the tab moves up to those that need you.
        let asked = tabs(10);
        assert!(asked.contains("Needs you  4") && asked.contains("Allow: push the branch"), "{asked}");
        // One was answered and one finished.
        let later = tabs(30);
        assert!(later.contains("Needs you  3") && later.contains("Finished  3") && later.contains("Pushing the branch"), "{later}");
        assert_eq!(tabs(STORY), start);
    }
}
