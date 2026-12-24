//! The Review tab. Left out: Thesaurus, Language, Changes and Ink
//! (online services, co-authoring, ink), Unshare Workbook.

use super::*;

pub const REVIEW: Tab = Tab {
    id: "review",
    label: "Review",
    keytip: "R",
    context: None,
    steps: steps::REVIEW,
    groups: &[
        Group {
            id: "review.proofing",
            label: "Proofing",
            keytip: "ZP",
            icon: fluent("text_grammar_checkmark"),
            controls: &[
                button(
                    "review.proofing.spelling",
                    "Spelling...",
                    "S",
                    fluent("text_grammar_checkmark"),
                    act!(ra::CheckSpelling),
                )
                .with(st::data_tool)
                .says("Check the spelling of the text of the sheet."),
                button(
                    "review.proofing.workbook_statistics",
                    "Workbook Statistics",
                    "B",
                    fluent("data_bar_vertical"),
                    act!(ra::WorkbookStatistics),
                )
                .says("Count what the sheet and the workbook hold."),
            ],
            launcher: None,
            templates: &[
                Template(&[Large("spelling"), Large("workbook_statistics")]),
                Template(&[Stack(3, &[Lab("spelling"), Lab("workbook_statistics")])]),
            ],
        },
        Group {
            id: "review.performance",
            label: "Performance",
            keytip: "ZE",
            icon: zcel("check_performance"),
            controls: &[toggle(
                "review.performance.check_performance",
                "Check Performance",
                "K",
                zcel("check_performance"),
                act!(ra::CheckPerformance),
            )
            .with(st::check_performance)
            .says("Find empty cells with formatting nothing needs, and clear it.")],
            launcher: None,
            templates: &[Template(&[Large("check_performance")])],
        },
        Group {
            id: "review.accessibility",
            label: "Accessibility",
            keytip: "ZA",
            icon: fluent("accessibility_checkmark"),
            controls: &[toggle(
                "review.accessibility.check_accessibility",
                "Check Accessibility",
                "A",
                fluent("accessibility_checkmark"),
                act!(ra::CheckAccessibility),
            )
            .with(st::check_accessibility)
            .says("Find what makes the workbook hard to read for some people, and put it right.")],
            launcher: None,
            templates: &[Template(&[Large("check_accessibility")])],
        },
        Group {
            id: "review.comments",
            label: "Comments",
            keytip: "ZC",
            icon: fluent("comment_multiple"),
            controls: &[
                button(
                    "review.comments.new_comment",
                    "New Comment",
                    "C",
                    fluent("comment_add"),
                    act!(ra::NewComment),
                )
                .says("Start a comment thread on the cell."),
                button(
                    "review.comments.delete",
                    "Delete",
                    "D",
                    fluent("comment_dismiss"),
                    act!(ra::DeleteComment),
                )
                .says("Delete the cell's comment thread."),
                button(
                    "review.comments.previous_comment",
                    "Previous Comment",
                    "V",
                    fluent("comment_arrow_left"),
                    act!(ra::PreviousComment),
                )
                .says("Go to the comment before this cell."),
                button(
                    "review.comments.next_comment",
                    "Next Comment",
                    "N",
                    fluent("comment_arrow_right"),
                    act!(ra::NextComment),
                )
                .says("Go to the comment after this cell."),
                toggle(
                    "review.comments.show_comments",
                    "Show Comments",
                    "H1",
                    fluent("comment_multiple"),
                    act!(ra::ShowComments),
                )
                .with(st::show_comments)
                .says("Show the pane that lists the sheet's comment threads."),
            ],
            launcher: None,
            templates: &[
                Template(&[
                    Large("new_comment"),
                    Large("delete"),
                    Large("previous_comment"),
                    Large("next_comment"),
                    Large("show_comments"),
                ]),
                Template(&[
                    Large("new_comment"),
                    Large("delete"),
                    Stack(
                        3,
                        &[
                            Lab("previous_comment"),
                            Lab("next_comment"),
                            Lab("show_comments"),
                        ],
                    ),
                ]),
                Template(&[
                    Large("new_comment"),
                    Large("delete"),
                    Stack(
                        3,
                        &[
                            Ico("previous_comment"),
                            Ico("next_comment"),
                            Ico("show_comments"),
                        ],
                    ),
                ]),
            ],
        },
        Group {
            id: "review.notes",
            label: "Notes",
            keytip: "Z3",
            icon: fluent("note"),
            controls: &[
                dropdown("review.notes.notes", "Notes", "T", fluent("note"), |f| {
                    vec![
                        MenuItem::action("New Note", ra::EditNote),
                        MenuItem::action("Edit Note", ra::EditNote),
                        MenuItem::action("Delete Note", ra::DeleteNote),
                        MenuItem::separator(),
                        MenuItem::action("Previous Note", ra::PreviousNote),
                        MenuItem::action("Next Note", ra::NextNote),
                        MenuItem::action("Show/Hide Note", ra::ToggleNote),
                        MenuItem::action("Show All Notes", ra::ShowAllNotes)
                            .checked(f.all_notes_shown),
                        MenuItem::action("Convert to Comments", ra::ConvertToComments),
                    ]
                })
                .says("Add a note to the cell, change it or delete it."),
            ],
            launcher: None,
            templates: &[Template(&[Large("notes")])],
        },
        Group {
            id: "review.protect",
            label: "Protect",
            keytip: "ZH",
            icon: fluent("lock_closed"),
            controls: &[
                button(
                    "review.protect.protect_sheet",
                    "Protect Sheet...",
                    "PS",
                    zcel("protect_sheet"),
                    Run::Action(|f| {
                        if f.sheet_protected {
                            Box::new(ra::UnprotectSheet)
                        } else {
                            Box::new(ra::ProtectSheet)
                        }
                    }),
                )
                .with(st::protect_sheet)
                .says("Keep the sheet's cells from being changed, or allow it again."),
                toggle(
                    "review.protect.protect_workbook",
                    "Protect Workbook...",
                    "PW",
                    zcel("protect_workbook"),
                    Run::Action(|f| {
                        if f.workbook_protected {
                            Box::new(ra::UnprotectWorkbook)
                        } else {
                            Box::new(ra::ProtectWorkbook)
                        }
                    }),
                )
                .with(st::protect_workbook)
                .says("Keep sheets from being added, moved, renamed or deleted."),
                button(
                    "review.protect.allow_edit_ranges",
                    "Allow Edit Ranges",
                    "U1",
                    zcel("allow_edit_ranges"),
                    act!(ra::AllowEditRanges),
                )
                .says("Name ranges that stay open on a protected sheet."),
            ],
            launcher: None,
            templates: &[Template(&[
                Large("protect_sheet"),
                Large("protect_workbook"),
                Large("allow_edit_ranges"),
            ])],
        },
    ],
};
