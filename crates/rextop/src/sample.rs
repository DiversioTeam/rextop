//! Invented data, until the real collectors exist.

use look::{Case, Facts, History, Id, Item, Machine, Memory, words};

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
            words!(Why, "10 pages, largest 2.4 GB"),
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
                        words!(Fact, "Undo for 10 minutes, then resume the session"),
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
                        words!(Fact, "Undo for 10 minutes, then resume the session"),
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
                        words!(Fact, "Undo for 10 minutes, then resume the session"),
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
                        words!(Fact, "Undo for 10 minutes, then resume the session"),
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
                        words!(Fact, "Undo for 10 minutes, then resume the session"),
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
                        words!(Fact, "Undo for 10 minutes, then resume the session"),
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
                        words!(Fact, "Anything typed but not sent"),
                        words!(Fact, "Undo for 10 minutes, then resume the session"),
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
                        words!(Fact, "Anything typed but not sent"),
                        words!(Fact, "Undo for 10 minutes, then resume the session"),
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
                        words!(Fact, "Undo for 10 minutes, then resume the session"),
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
                        words!(Fact, "Anything typed but not sent"),
                        words!(Fact, "Undo for 10 minutes, then resume the session"),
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
                        words!(Fact, "Anything typed but not sent"),
                        words!(Fact, "Undo for 10 minutes, then resume the session"),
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
                        words!(Fact, "Anything typed but not sent"),
                        words!(Fact, "Undo for 10 minutes, then resume the session"),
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
                        words!(Fact, "Undo for 10 minutes, then resume the session"),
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
                        words!(Fact, "Anything typed but not sent"),
                        words!(Fact, "Undo for 10 minutes, then resume the session"),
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

/// A busy server and a quiet Mac.
#[must_use]
pub fn facts() -> Facts {
    let machine = Machine {
        name: words!(Name, "atlas"),
        memory: Memory { total_mb: 62_500, free_mb: 29_900, waiting: false, minutes_old: 0 },
        news: vec![words!(Fact, "Swap is full, no pressure"), words!(Fact, "Reviewer is using 444% CPU")],
        others: vec![(words!(Name, "studio"), Memory { total_mb: 64_000, free_mb: 41_000, waiting: false, minutes_old: 0 })],
    };
    let history = History {
        hours: 36,
        free_mb: vec![
            44000, 44000, 43000, 43000, 41000, 42000, 40000, 38000, 38000, 39000, 36000, 35000, 36000, 34000, 33000, 33000, 31000, 32000, 30000, 30000,
        ],
        grew: vec![
            (words!(Name, "Screenshots"), 4600),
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
