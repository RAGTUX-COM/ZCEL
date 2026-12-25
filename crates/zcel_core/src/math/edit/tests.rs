use super::*;
use crate::TextBuffer;

fn r(text: &str) -> Element {
    Element::Run(Run::new(text))
}

/// One of every structure, with what the linear form cannot say.
fn every() -> Row {
    let upright = Element::Run(Run {
        text: "d".to_owned(),
        style: Style::plain(),
    });
    let double = Element::Run(Run {
        text: "R".to_owned(),
        style: Style {
            italic: false,
            bold: true,
            face: Face::DoubleStruck,
            normal: true,
            literal: true,
        },
    });
    vec![
        r("a+"),
        upright,
        double,
        Element::Fraction {
            kind: FractionKind::Skewed,
            num: vec![r("1")],
            den: vec![],
        },
        Element::Script {
            base: vec![r("x")],
            sub: None,
            sup: Some(vec![r("2")]),
            before: false,
        },
        Element::Script {
            base: vec![r("x")],
            sub: Some(vec![r("i")]),
            sup: Some(vec![]),
            before: true,
        },
        Element::Radical {
            degree: Some(vec![r("3")]),
            body: vec![r("x")],
        },
        Element::Radical {
            degree: None,
            body: vec![],
        },
        Element::Nary {
            op: '∑',
            under_over: Some(false),
            sub: Some(vec![r("i=1")]),
            sup: None,
            body: vec![r("i")],
        },
        Element::Nary {
            op: '∫',
            under_over: Some(true),
            sub: None,
            sup: Some(vec![r("b")]),
            body: vec![],
        },
        Element::Delimited {
            open: Some('['),
            close: None,
            separator: ',',
            parts: vec![vec![r("a")], vec![], vec![r("c")]],
        },
        Element::Matrix {
            rows: vec![vec![vec![r("a")], vec![r("b")]], vec![vec![], vec![r("d")]]],
            places: false,
        },
        Element::Matrix {
            rows: vec![vec![vec![], vec![]]],
            places: true,
        },
        Element::Accent {
            mark: '\u{302}',
            body: vec![r("x")],
        },
        Element::Bar {
            over: true,
            body: vec![r("x")],
        },
        Element::GroupChar {
            mark: '⏞',
            over: true,
            on_line: false,
            body: vec![r("x")],
        },
        Element::GroupChar {
            mark: '→',
            over: false,
            on_line: true,
            body: vec![r("x")],
        },
        Element::Limit {
            over: false,
            base: vec![r("lim")],
            limit: vec![r("n→∞")],
        },
        Element::Function {
            name: vec![r("sin")],
            body: vec![r("x")],
        },
        Element::Array {
            rows: vec![vec![r("a&=b")], vec![r("c&=d")]],
        },
        Element::Box(vec![r("x")]),
        Element::Border {
            body: vec![r("x")],
            hidden: [true, false, true, false],
            strikes: [false, true, false, true],
        },
        Element::Phantom {
            body: vec![r("x")],
            show: true,
            zero: [true, false, true],
        },
    ]
}

#[test]
fn a_tree_comes_back_from_its_line_as_it_was() {
    let row = every();
    let line = encode(&row);
    assert_eq!(decode(&line), row);
    assert_eq!(normal(&line), line);
    // Letters typed are a run, as typed.
    assert_eq!(decode("a/b"), vec![r("a/b")]);
    assert_eq!(encode(&vec![r("a/b")]), "a/b");
    // Deeper yet, one in another.
    let deep = vec![Element::Fraction {
        kind: FractionKind::Bar,
        num: row.clone(),
        den: vec![Element::Box(row)],
    }];
    assert_eq!(decode(&encode(&deep)), deep);
}

#[test]
fn a_broken_line_is_read_as_far_as_it_makes_sense() {
    let fraction = encode(&vec![Element::Fraction {
        kind: FractionKind::Bar,
        num: vec![r("a")],
        den: vec![r("b")],
    }]);
    // Without its end it ends with the line.
    let cut = fraction.strip_suffix(CLOSE).unwrap();
    assert_eq!(normal(cut), fraction);
    // Marks that belong to nothing are passed over.
    assert_eq!(normal(&format!("x{CLOSE}y{SEP}z{HEAD_END}")), "xyz");
    // A head cut off leaves the letters of its rows.
    let headless: String = fraction.chars().filter(|c| *c != HEAD_END).collect();
    assert_eq!(decode(&headless), vec![r("F0ab")]);
    // The ends of lines and the marks about an equation are no letters.
    assert_eq!(normal(&format!("a\nb{ZONE_TREE}c{ZONE_END}")), "abc");
    // Nothing is read without end, however deep.
    let deep = format!("{OPEN}X{HEAD_END}").repeat(500);
    assert!(decode(&deep).len() <= 1);
    let wide = format!("{OPEN}X{HEAD_END}{CLOSE}").repeat(MAX_ELEMENTS + 50);
    assert!(decode(&wide).len() <= MAX_ELEMENTS);
}

fn fraction_in_text() -> String {
    encode(&vec![
        r("a"),
        Element::Fraction {
            kind: FractionKind::Bar,
            num: vec![r("xy")],
            den: vec![],
        },
        Element::Run(Run {
            text: "sin".to_owned(),
            style: Style::plain(),
        }),
        r("b"),
    ])
}

#[test]
fn every_place_is_in_a_row_of_the_tree() {
    let line = fraction_in_text();
    let equation = Equation {
        row: decode(&line),
        ..Equation::default()
    };
    let (all, spans) = places(&line);
    assert_eq!(spans.len(), equation.rows().len());
    // The rows are numbered as the tree numbers them, and each holds as
    // many places as it has letters and structures, and one more.
    for (n, row) in equation.rows().iter().enumerate() {
        let units: usize = (row.iter())
            .map(|e| match e {
                Element::Run(run) => run.text.chars().count(),
                _ => 1,
            })
            .sum();
        let most = all.iter().filter(|p| p.row == n).map(|p| p.unit).max();
        assert_eq!(most, Some(units), "row {n}");
        assert_eq!(spans[n].row, n);
    }
    // Along the line: before a, before the fraction, in the numerator
    // (three places), in the denominator (one), after it, in the letters
    // set by hand and after them.
    let rows: Vec<(usize, usize)> = all.iter().map(|p| (p.row, p.unit)).collect();
    assert_eq!(
        rows,
        [
            (0, 0),
            (0, 1),
            (1, 0),
            (1, 1),
            (1, 2),
            (2, 0),
            (0, 2),
            (0, 2),
            (0, 3),
            (0, 4),
            (0, 5),
            (0, 5),
            (0, 6)
        ]
    );
    // The caret does not rest twice at one spot about letters set by hand.
    let rests: Vec<bool> = all.iter().map(|p| p.rests).collect();
    assert_eq!(
        rests,
        [
            true, true, true, true, true, true, true, false, true, true, true, false, true
        ]
    );
    let after_fraction = all[6].at;
    assert_eq!(rest(&line, all[7].at, true), all[8].at);
    assert_eq!(rest(&line, all[7].at, false), after_fraction);
    assert_eq!(rest(&line, all[11].at, true), all[12].at);
    // In the head of a structure it goes on into the first row, or back
    // before it.
    let in_head = all[1].at + OPEN.len_utf8();
    assert_eq!(rest(&line, in_head, true), all[2].at);
    assert_eq!(rest(&line, in_head, false), all[1].at);
}

#[test]
fn a_selection_takes_whole_structures() {
    let line = fraction_in_text();
    let (all, spans) = places(&line);
    let fraction = spans[1].structure.clone();
    assert_eq!(&line[fraction.clone()], &line[all[1].at..all[6].at]);
    // Within one row it stays as it is.
    assert_eq!(balanced(&line, all[2].at..all[4].at), all[2].at..all[4].at);
    assert_eq!(balanced(&line, all[0].at..all[1].at), all[0].at..all[1].at);
    // From the numerator to the denominator, or out of the fraction, it
    // is all of the fraction.
    assert_eq!(balanced(&line, all[3].at..all[5].at), fraction);
    assert_eq!(balanced(&line, all[3].at..all[6].at), fraction);
    assert_eq!(balanced(&line, all[0].at..all[3].at), 0..fraction.end);
    // One structure in another: out of the inner one's row into the
    // outer one's other row is all of the outer.
    let nested = encode(&vec![Element::Fraction {
        kind: FractionKind::Bar,
        num: vec![r("p")],
        den: vec![
            Element::Radical {
                degree: None,
                body: vec![r("q")],
            },
            r("s"),
        ],
    }]);
    let (inner, rows) = places(&nested);
    assert_eq!(rows[1].structure, 0..nested.len());
    assert_eq!(rows[2].structure, 0..nested.len());
    let in_root = inner.iter().find(|p| p.row == 3).unwrap().at;
    let in_num = inner.iter().find(|p| p.row == 1).unwrap().at;
    let after_root = inner.iter().rfind(|p| p.row == 2).unwrap().at;
    assert_eq!(balanced(&nested, in_num..in_root), 0..nested.len());
    assert_eq!(
        balanced(&nested, in_root..after_root),
        rows[3].structure.start..after_root
    );
    // The mark a key would take out names its structure.
    let close = all[6].at - CLOSE.len_utf8();
    assert_eq!(structure_of(&line, close), Some(fraction.clone()));
    assert_eq!(structure_of(&line, all[1].at), Some(fraction.clone()));
    assert_eq!(
        structure_of(&line, all[5].at - SEP.len_utf8()),
        Some(fraction)
    );
    assert_eq!(structure_of(&line, 0), None);
    // Part of letters set by hand and what is after them: all of them.
    let hand = all[6].at..all[11].at;
    assert_eq!(structure_of(&line, hand.start), Some(hand.clone()));
    assert_eq!(
        balanced(&line, all[9].at..line.len()),
        hand.start..line.len()
    );
    assert_eq!(balanced(&line, all[8].at..all[9].at), all[8].at..all[9].at);
}

/// Types `keys` into a line at its end, a space building up.
fn type_in(line: &mut String, keys: &str) {
    for key in keys.chars() {
        line.push(key);
        if key == ' '
            && let Some((built, caret)) = built_up(line, line.len())
        {
            assert_eq!(caret, built.len());
            *line = built;
        }
    }
}

fn shown(line: &str) -> String {
    linear::write(&Equation {
        row: decode(line),
        ..Equation::default()
    })
}

#[test]
fn a_space_builds_up_what_is_before_it() {
    let mut line = String::new();
    type_in(&mut line, "a/b");
    assert_eq!(decode(&line), vec![r("a/b")]);
    type_in(&mut line, " ");
    let [Element::Fraction { num, den, .. }] = &decode(&line)[..] else {
        panic!("{:?}", decode(&line));
    };
    assert_eq!((num, den), (&vec![r("𝑎")], &vec![r("𝑏")]));
    // What was built stays, and is an operand of what is typed next.
    type_in(&mut line, "+x^2 ");
    let row = decode(&line);
    assert!(matches!(row[0], Element::Fraction { .. }), "{row:?}");
    assert!(matches!(row[2], Element::Script { .. }), "{row:?}");
    assert_eq!(shown(&line), "a/b+x^2");
    type_in(&mut line, "^3 ");
    assert_eq!(shown(&line), "a/b+〖x^2〗^3");

    // A name is its sign, a sum ranges over what is typed after it, and a
    // function is applied to it.
    let mut line = String::new();
    type_in(&mut line, "\\alpha ");
    assert_eq!(line, "𝛼");
    type_in(&mut line, "+\\sum_(i=1)^n ");
    let row = decode(&line);
    assert!(
        matches!(&row[1], Element::Nary { body, .. } if body.is_empty()),
        "{row:?}"
    );
    type_in(&mut line, "i^2 ");
    let row = decode(&line);
    assert!(
        matches!(&row[1], Element::Nary { body, .. } if matches!(body[..], [Element::Script { .. }])),
        "{row:?}"
    );
    let mut line = String::new();
    type_in(&mut line, "sin ");
    type_in(&mut line, "x ");
    assert!(
        matches!(decode(&line)[..], [Element::Function { .. }]),
        "{:?}",
        decode(&line)
    );

    // In a row of a structure only that row is built, and the caret stays
    // in it.
    let line = encode(&vec![Element::Fraction {
        kind: FractionKind::Bar,
        num: vec![r("x^2 ")],
        den: vec![r("y_1")],
    }]);
    let (all, _) = places(&line);
    let end_of_numerator = all.iter().rfind(|p| p.row == 1).unwrap().at;
    let (built, caret) = built_up(&line, end_of_numerator).unwrap();
    let [Element::Fraction { num, den, .. }] = &decode(&built)[..] else {
        panic!("{:?}", decode(&built));
    };
    assert!(matches!(num[..], [Element::Script { .. }]));
    assert_eq!(den, &vec![r("y_1")]);
    let (all, _) = places(&built);
    assert_eq!(all.iter().rfind(|p| p.row == 1).unwrap().at, caret);
    // All of it at once, the innermost rows first.
    let whole = built_whole(decode(&line));
    let [Element::Fraction { num, den, .. }] = &whole[..] else {
        panic!("{whole:?}");
    };
    assert!(matches!(num[..], [Element::Script { .. }]));
    assert!(matches!(den[..], [Element::Script { .. }]));

    // Among letters set by hand a space is a space.
    let hand = encode(&vec![Element::Run(Run {
        text: "a/b ".to_owned(),
        style: Style {
            normal: true,
            ..Style::default()
        },
    })]);
    let inside = hand.len() - CLOSE.len_utf8();
    assert_eq!(built_up(&hand, inside), None);
}

#[test]
fn what_is_copied_is_the_linear_form_without_marks() {
    let fraction = Equation {
        row: vec![Element::Fraction {
            kind: FractionKind::Bar,
            num: vec![r("𝑎")],
            den: vec![r("𝑏")],
        }],
        ..Equation::default()
    };
    let text = format!("So {} it is", zone(&fraction));
    assert_eq!(plain(&text, 0..text.len()), "So a/b it is");
    assert_eq!(zones(&text).len(), 1);
    // A part of the equation alone.
    let inside = zones(&text)[0].clone();
    assert_eq!(plain(&text, inside.clone()), "a/b");
    let (all, _) = places(&text[inside.clone()]);
    let numerator = inside.start + all[1].at..inside.start + all[2].at;
    assert_eq!(plain(&text, numerator), "a");
    // An equation in linear form between its marks stays as typed.
    let linear = format!("x {ZONE_START}a/b{ZONE_END} y");
    assert_eq!(plain(&linear, 0..linear.len()), "x a/b y");
    assert!(zones(&linear).is_empty());
}

/// A shape's text being typed in, the caret in an empty equation.
fn typing() -> TextBuffer {
    let mut buffer = TextBuffer::new(format!("So {ZONE_TREE}{ZONE_END} it is"));
    let inside = zones(buffer.text())[0].start;
    buffer.move_to(inside, false);
    buffer
}

/// Does `key` to the buffer and settles it.
fn press(buffer: &mut TextBuffer, key: impl FnOnce(&mut TextBuffer)) {
    let was = buffer.clone();
    key(buffer);
    settle(&was, buffer);
}

fn keys(buffer: &mut TextBuffer, typed: &str) {
    for c in typed.chars() {
        press(buffer, |b| b.insert(&c.to_string()));
    }
}

/// The equation of the buffer in linear form, a bar where the caret is.
fn seen(buffer: &TextBuffer) -> String {
    let zone = zones(buffer.text())[0].clone();
    let caret = buffer.cursor();
    assert!(zone.start <= caret && caret <= zone.end, "the caret left");
    let (before, after) = buffer.text()[zone].split_at(caret - zones(buffer.text())[0].start);
    // A sign that is a letter of its own stands for the caret.
    let row = decode(&format!("{before}¦{after}"));
    linear::write(&Equation {
        row,
        ..Equation::default()
    })
}

#[test]
fn typing_builds_an_equation_up_with_the_caret_in_it() {
    let mut buffer = typing();
    keys(&mut buffer, "x=a/b");
    assert_eq!(seen(&buffer), "x=a/b¦");
    assert_eq!(
        decode(&buffer.text()[zones(buffer.text())[0].clone()]).len(),
        1
    );
    keys(&mut buffer, " ");
    assert_eq!(seen(&buffer), "x=a/b¦");
    let row = decode(&buffer.text()[zones(buffer.text())[0].clone()]);
    assert!(matches!(row[1], Element::Fraction { .. }), "{row:?}");

    // The arrow keys go through the fraction as it is read: after it,
    // the end of the denominator, its start, the end of the numerator.
    let mut at = Vec::new();
    for _ in 0..6 {
        press(&mut buffer, TextBuffer::move_left);
        at.push(seen(&buffer));
    }
    assert_eq!(
        at,
        [
            "x=a/(b¦)",
            "x=a/(¦b)",
            "x=(a¦)/b",
            "x=(¦a)/b",
            "x=¦a/b",
            "x¦=a/b"
        ]
    );
    // And back; what is typed in the numerator is the numerator's.
    for _ in 0..3 {
        press(&mut buffer, TextBuffer::move_right);
    }
    assert_eq!(seen(&buffer), "x=(a¦)/b");
    keys(&mut buffer, "+1");
    assert_eq!(seen(&buffer), "x=(a+1¦)/b");
    // A space there builds the numerator only.
    keys(&mut buffer, "^2 ");
    assert_eq!(seen(&buffer), "x=(a+1^2¦)/b");
    // Past the end of the equation the text goes on.
    press(&mut buffer, TextBuffer::move_end);
    assert_eq!(buffer.split_at_cursor().1, "");
    keys(&mut buffer, "!");
    assert!(buffer.text().ends_with(" it is!"));
}

#[test]
fn backspace_selects_a_structure_before_it_takes_it_out() {
    let mut buffer = typing();
    keys(&mut buffer, "1+a/b ");
    assert_eq!(seen(&buffer), "1+a/b¦");
    let whole = buffer.text().to_owned();
    press(&mut buffer, TextBuffer::backspace);
    // Nothing went; the fraction is selected.
    assert_eq!(buffer.text(), whole);
    assert_eq!(plain(&whole, buffer.selection().unwrap()), "a/b");
    press(&mut buffer, TextBuffer::backspace);
    assert_eq!(seen(&buffer), "1+¦");
    assert_eq!(buffer.selection(), None);

    // So at the start of a row of it, and with Delete before it.
    keys(&mut buffer, "a/b ");
    press(&mut buffer, TextBuffer::move_left);
    press(&mut buffer, TextBuffer::move_left);
    assert_eq!(seen(&buffer), "1+a/(¦b)");
    press(&mut buffer, TextBuffer::backspace);
    assert_eq!(plain(buffer.text(), buffer.selection().unwrap()), "a/b");
    press(&mut buffer, TextBuffer::move_left);
    assert_eq!(seen(&buffer), "1+¦a/b");
    press(&mut buffer, TextBuffer::delete);
    assert_eq!(plain(buffer.text(), buffer.selection().unwrap()), "a/b");
    press(&mut buffer, TextBuffer::delete);
    assert_eq!(seen(&buffer), "1+¦");

    // A letter goes at once.
    press(&mut buffer, TextBuffer::backspace);
    assert_eq!(seen(&buffer), "1¦");
    // At the start of the equation, all of it is selected first.
    press(&mut buffer, TextBuffer::move_left);
    press(&mut buffer, TextBuffer::backspace);
    let selected = buffer.selection().unwrap();
    assert_eq!(&buffer.text()[selected], format!("{ZONE_TREE}1{ZONE_END}"));
    press(&mut buffer, TextBuffer::backspace);
    assert_eq!(buffer.text(), "So  it is");
}

#[test]
fn a_selection_is_of_whole_structures_and_whole_equations() {
    let mut buffer = typing();
    keys(&mut buffer, "1+a/b ");
    // From the denominator out to the left: all of the fraction.
    press(&mut buffer, TextBuffer::move_left);
    for _ in 0..2 {
        press(&mut buffer, TextBuffer::select_left);
    }
    assert_eq!(plain(buffer.text(), buffer.selection().unwrap()), "a/b");
    // On out of the equation: all of the equation, marks and all.
    for _ in 0..4 {
        press(&mut buffer, TextBuffer::select_left);
    }
    let selected = &buffer.text()[buffer.selection().unwrap()];
    assert!(
        selected.starts_with(' ') && selected.ends_with(ZONE_END),
        "{selected:?}"
    );
    assert_eq!(plain(buffer.text(), buffer.selection().unwrap()), " 1+a/b");
    // Typed over, the equation is gone and nothing of it is left behind.
    keys(&mut buffer, "-");
    assert_eq!(buffer.text(), "So- it is");
}

#[test]
fn what_is_no_tree_is_made_one() {
    // A line break typed in an equation is not kept: it would end the
    // paragraph in the middle of it.
    let mut buffer = typing();
    keys(&mut buffer, "ab");
    press(&mut buffer, TextBuffer::move_left);
    press(&mut buffer, |b| b.insert("\n"));
    assert_eq!(seen(&buffer), "a¦b");
    press(&mut buffer, |b| b.insert("x\ty"));
    assert_eq!(seen(&buffer), "axy¦b");
    // Half a structure pasted is closed.
    let fraction = encode(&vec![Element::Fraction {
        kind: FractionKind::Bar,
        num: vec![r("p")],
        den: vec![r("q")],
    }]);
    let half = fraction.strip_suffix(CLOSE).unwrap().to_owned();
    press(&mut buffer, |b| b.insert(&half));
    let zone = zones(buffer.text())[0].clone();
    assert_eq!(normal(&buffer.text()[zone.clone()]), &buffer.text()[zone]);
    assert!(buffer.text().ends_with(" it is"));
}

#[test]
fn a_line_is_spelled_for_a_file_and_read_back() {
    let row = vec![
        r("{a|b};~"),
        Element::Delimited {
            open: None,
            close: Some(']'),
            separator: '|',
            parts: vec![vec![Element::Run(Run {
                text: "x".into(),
                style: Style {
                    bold: true,
                    ..Style::default()
                },
            })]],
        },
    ];
    let line = encode(&row);
    let spelled = spelled(&line);
    assert!(spelled.chars().all(|c| !is_structure_mark(c)), "{spelled}");
    assert_eq!(unspelled(&spelled), line);
    assert_eq!(decode(&unspelled(&spelled)), row);
    assert_eq!(
        super::spelled(&encode(&vec![Element::Radical {
            degree: None,
            body: vec![r("x")],
        }])),
        "{R0|x}"
    );
}

#[test]
fn what_was_selected_goes_in_the_first_empty_row() {
    let fraction = encode(&vec![Element::Fraction {
        kind: FractionKind::Bar,
        num: vec![],
        den: vec![],
    }]);
    assert_eq!(
        decode(&filled(&fraction, "x")),
        [Element::Fraction {
            kind: FractionKind::Bar,
            num: vec![r("x")],
            den: vec![],
        }]
    );
    // A function's name is no empty row: its argument is.
    let sine = encode(&vec![Element::Function {
        name: vec![Element::Run(Run {
            text: "sin".into(),
            style: Style::plain(),
        })],
        body: vec![],
    }]);
    let [Element::Function { body, .. }] = &decode(&filled(&sine, "x"))[..] else {
        panic!();
    };
    assert_eq!(body, &[r("x")]);
}

#[test]
fn letters_are_made_ordinary_text_and_mathematics_again() {
    let ordinary = Style {
        normal: true,
        italic: false,
        ..Style::default()
    };
    let text = |text: &str| {
        Element::Run(Run {
            text: text.into(),
            style: ordinary,
        })
    };
    // The middle of a run.
    let (line, at) = with_normal("abcd", 1..3, true);
    assert_eq!(decode(&line), [r("a"), text("bc"), r("d")]);
    assert_eq!(set_by_hand(&line, line.find('c').unwrap()), Some(ordinary));
    assert_eq!(set_by_hand(&line, line.len()), None);
    assert_eq!(decode(&line[at..]), [r("d")]);
    // Part of that back again, and the rest of it.
    let b = line.find('b').unwrap();
    let (back, _) = with_normal(&line, b..b + 1, false);
    assert_eq!(decode(&back), [r("ab"), text("c"), r("d")]);
    let (back, at) = with_normal(&back, 0..back.len(), false);
    assert_eq!((back.as_str(), at), ("abcd", 4));
    // Through a structure: its letters too, the structure as it is.
    let power = encode(&vec![
        r("x"),
        Element::Script {
            base: vec![r("y")],
            sub: None,
            sup: Some(vec![r("2")]),
            before: false,
        },
    ]);
    let (line, _) = with_normal(&power, 0..power.len(), true);
    assert_eq!(
        decode(&line),
        [
            text("x"),
            Element::Script {
                base: vec![text("y")],
                sub: None,
                sup: Some(vec![text("2")]),
                before: false,
            },
        ]
    );
}

/// The rows of the buffer's equation, and how it reads.
fn line_of(buffer: &TextBuffer) -> String {
    buffer.text()[zones(buffer.text())[0].clone()].to_owned()
}

#[test]
fn of_two_marks_side_by_side_the_one_at_the_caret_goes() {
    // a over (b over c): between the ends of the two fractions Backspace
    // is after the inner one, and Delete before the end of the outer.
    let mut buffer = typing();
    keys(&mut buffer, "a/(b/c) ");
    press(&mut buffer, TextBuffer::move_left);
    assert_eq!(seen(&buffer), "a/(b/c¦)");
    press(&mut buffer, TextBuffer::backspace);
    assert_eq!(plain(buffer.text(), buffer.selection().unwrap()), "b/c");
    press(&mut buffer, TextBuffer::move_right);
    press(&mut buffer, TextBuffer::delete);
    assert_eq!(plain(buffer.text(), buffer.selection().unwrap()), "a/(b/c)");
}

#[test]
fn a_word_taken_out_takes_no_mark_with_it() {
    // Ctrl+Backspace at the end of a structure and in it: the structure
    // is selected, and what is after it does not end up in it.
    let mut buffer = typing();
    keys(&mut buffer, "x+a/(b/c) ");
    keys(&mut buffer, "+y");
    let whole = buffer.text().to_owned();
    for _ in 0..2 {
        press(&mut buffer, TextBuffer::move_left);
    }
    press(&mut buffer, TextBuffer::delete_word_back);
    assert_eq!(buffer.text(), whole);
    assert_eq!(plain(&whole, buffer.selection().unwrap()), "a/(b/c)");
    // A word of letters goes, and no more.
    press(&mut buffer, |b| b.move_right());
    press(&mut buffer, TextBuffer::move_left);
    press(&mut buffer, TextBuffer::move_left);
    press(&mut buffer, TextBuffer::delete_word_back);
    assert_eq!(seen(&buffer), "x+a/(b/(¦))+y");
}

#[test]
fn delete_before_letters_set_by_hand_takes_the_letter() {
    let hand = |text: &str| {
        Element::Run(Run {
            text: text.to_owned(),
            style: Style::plain(),
        })
    };
    let line = encode(&vec![r("a"), hand("sin"), r("b")]);
    let mut buffer = TextBuffer::new(format!("{ZONE_TREE}{line}{ZONE_END}"));
    let start = ZONE_TREE.len_utf8();
    buffer.move_to(start + 1, false);
    press(&mut buffer, TextBuffer::delete);
    assert_eq!(decode(&line_of(&buffer)), [r("a"), hand("in"), r("b")]);
    for _ in 0..2 {
        press(&mut buffer, TextBuffer::move_right);
    }
    press(&mut buffer, TextBuffer::delete);
    assert_eq!(decode(&line_of(&buffer)), [r("a"), hand("in")]);
    assert_eq!(buffer.selection(), None);
}

#[test]
fn a_selection_can_be_made_smaller_again() {
    let mut buffer = typing();
    keys(&mut buffer, "1+a/b ");
    keys(&mut buffer, "+2");
    // From the end over the fraction, and back.
    for _ in 0..3 {
        press(&mut buffer, TextBuffer::select_left);
    }
    assert_eq!(plain(buffer.text(), buffer.selection().unwrap()), "a/b+2");
    press(&mut buffer, TextBuffer::select_right);
    assert_eq!(plain(buffer.text(), buffer.selection().unwrap()), "+2");
    for _ in 0..2 {
        press(&mut buffer, TextBuffer::select_right);
    }
    assert_eq!(buffer.selection(), None);
    // The other way about, with all of the equation.
    press(&mut buffer, TextBuffer::move_end);
    let end = buffer.cursor();
    buffer.move_to(zones(buffer.text())[0].end + ZONE_END.len_utf8(), false);
    press(&mut buffer, TextBuffer::select_left);
    assert_eq!(plain(buffer.text(), buffer.selection().unwrap()), "1+a/b+2");
    press(&mut buffer, TextBuffer::select_right);
    assert_eq!(buffer.selection(), None);
    assert!(buffer.cursor() < end);
    buffer.move_to(0, false);
    for _ in 0..4 {
        press(&mut buffer, TextBuffer::select_right);
    }
    assert_eq!(
        plain(buffer.text(), buffer.selection().unwrap()),
        "So 1+a/b+2"
    );
    press(&mut buffer, TextBuffer::select_left);
    assert_eq!(plain(buffer.text(), buffer.selection().unwrap()), "So ");
}

#[test]
fn a_structure_put_among_letters_set_by_hand_stands_between_them() {
    let ordinary = Style {
        normal: true,
        ..Style::plain()
    };
    let text = |text: &str| {
        Element::Run(Run {
            text: text.to_owned(),
            style: ordinary,
        })
    };
    let root = Element::Radical {
        degree: None,
        body: vec![r("x")],
    };
    let line = encode(&vec![text("abcd")]);
    let at = line.find('c').unwrap();
    let put = format!(
        "{}{}{}",
        &line[..at],
        encode(&vec![root.clone()]),
        &line[at..]
    );
    assert_eq!(decode(&put), [text("ab"), root, text("cd")]);
}

#[test]
fn a_space_before_a_space_builds_up_too() {
    let mut buffer = typing();
    press(&mut buffer, |b| b.insert("a/b c"));
    for _ in 0..2 {
        press(&mut buffer, TextBuffer::move_left);
    }
    press(&mut buffer, |b| b.insert(" "));
    assert!(matches!(
        decode(&line_of(&buffer))[0],
        Element::Fraction { .. }
    ));
}

#[test]
fn text_from_outside_has_no_marks() {
    let marked = format!(
        "a{ZONE_TREE}{}{ZONE_END}{ZONE_START}\u{1}\u{0}\n",
        fraction_in_text()
    );
    let clean = cleaned(&marked);
    assert!(!clean.contains(|c| is_zone_mark(c) || is_structure_mark(c)));
    assert!(clean.starts_with('a') && clean.ends_with('\n') && !clean.contains('\u{1}'));
    // An icon of a font that has its signs in a private plane is text.
    assert_eq!(cleaned("\u{F0001}\u{F0003}"), "\u{F0001}\u{F0003}");
    assert_eq!(encode(&vec![r("\u{F0001}")]), "\u{F0001}");
}

/// Every key at every place, over and over, leaves a tree and the caret
/// in a place of it.
#[test]
fn no_keys_leave_a_broken_tree() {
    // A small generator of its own: the same keys each run.
    let mut seed = 0x2545_F491_4F6C_DD1D_u64;
    let mut next = |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % n as u64) as usize
    };
    let typed = [
        "a", "/", "^", "_", "(", ")", " ", "√", "∑", "&", "\n", "x+1", "\\alpha",
    ];
    for _ in 0..200 {
        let line = encode(&every());
        let mut buffer = TextBuffer::new(format!("So {ZONE_TREE}{line}{ZONE_END} it\nis"));
        let start = next(buffer.text().len());
        press(&mut buffer, |b| b.move_to(start, false));
        for _ in 0..80 {
            let at = next(buffer.text().len() + 1);
            let key: &dyn Fn(&mut TextBuffer) = match next(18) {
                0 => &TextBuffer::move_left,
                1 => &TextBuffer::move_right,
                2 => &TextBuffer::select_left,
                3 => &TextBuffer::select_right,
                4 => &TextBuffer::backspace,
                5 => &TextBuffer::delete,
                6 => &TextBuffer::delete_word_back,
                7 => &|b| b.move_word(true, true),
                8 => &|b| b.move_word(false, false),
                9 => &TextBuffer::move_home,
                10 => &TextBuffer::select_end,
                11 => &|b| b.move_to(at, true),
                12 => &|b| b.move_to(at, false),
                13 => &|b| b.select_word_at(at),
                _ => &|b| b.insert(typed[at % typed.len()]),
            };
            press(&mut buffer, key);
            let text = buffer.text().to_owned();
            // Marks of equations come in pairs, and each holds a tree.
            let (opens, ends) = (
                text.matches(ZONE_TREE).count(),
                text.matches(ZONE_END).count(),
            );
            assert_eq!((opens, ends), (zones(&text).len(), zones(&text).len()));
            for zone in zones(&text) {
                assert_eq!(normal(&text[zone.clone()]), &text[zone]);
            }
            let outside = cleaned(&text).len();
            assert!(outside <= text.len());
            for end in [buffer.cursor(), buffer.anchor()] {
                let Some(zone) = zone_at(&text, end) else {
                    continue;
                };
                let (all, _) = places(&text[zone.clone()]);
                let place = all.iter().find(|p| p.at == end - zone.start);
                let place = place.unwrap_or_else(|| panic!("{end} is no place"));
                assert!(place.rests || buffer.selection().is_some());
            }
        }
    }
}
