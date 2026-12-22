use super::*;

fn document(text: String) -> Reader {
    let mut reader = Reader::new(
        "test".into(),
        None,
        PathBuf::new(),
        Content::Text(text),
        0,
        40,
        false,
    )
    .unwrap();
    reader.layout(40, 20, 1);
    reader
}

#[test]
fn find_highlights_repeated_literal_matches_and_cycles_in_both_directions() {
    let mut r = document("É.x é.X éax\né.x".into());
    r.find("é.x".into()).unwrap();
    assert_eq!(
        r.highlights(0).collect::<Vec<_>>(),
        vec![(0..4, true), (5..9, false)]
    );
    assert_eq!(r.highlights(1).collect::<Vec<_>>(), vec![(0..4, false)]);
    r.key(Char('n')).unwrap();
    assert_eq!(r.offset(), 5);
    r.key(Char('N')).unwrap();
    r.key(Char('N')).unwrap();
    assert_eq!(r.search_status().as_deref(), Some("3/3"));
    assert_eq!(r.highlights(1).next(), Some((0..4, true)));
    r.find(String::new()).unwrap();
    assert_eq!(r.highlights(0).count(), 0);
}

#[test]
fn phrase_highlights_span_pages_and_survive_reflow() {
    let mut r = document("apple green".into());
    r.layout(6, 1, 2);
    r.find("apple green".into()).unwrap();
    assert_eq!(r.page_count(), 2);
    assert_eq!(r.highlights(0).next(), Some((0..5, true)));
    assert_eq!(r.highlights(1).next(), Some((0..5, true)));
    r.layout(40, 5, 1);
    assert_eq!(r.highlights(0).next(), Some((0..11, true)));
}

#[test]
fn bookmarks_follow_text_after_reflow_and_can_be_removed_individually() {
    let mut r = document("one\ntwo\nthree\nfour\nfive\nsix".into());
    r.layout(40, 2, 1);
    r.key(PageDown).unwrap();
    r.edit_bookmark();
    r.key(Home).unwrap();
    r.edit_bookmark();
    r.layout(30, 3, 1);
    assert!(r.bookmarked(0));
    r.key(Char('B')).unwrap();
    r.key(Down).unwrap();
    r.key(Enter).unwrap();
    assert_eq!(r.line(r.pos).1, "three");
    r.layout(40, 1, 1);
    assert!(r.bookmarked(2));
    r.key(Char('B')).unwrap();
    r.edit_bookmark();
    assert!(!r.bookmarked(2));
    assert!(r.bookmarked(0));
    r.edit_bookmark();
    r.key(Enter).unwrap();
    assert!(r.bookmarks.is_empty());
    assert_eq!(r.sidebar, None);
}

#[test]
fn next_and_previous_turn_pages_unless_find_is_active() {
    let mut r = document("one hit\nanother hit\nthree\nfour\nfive".into());
    r.layout(40, 2, 1);
    r.key(Char('n')).unwrap();
    assert_eq!(r.page_index(), 1);
    r.key(Char('N')).unwrap();
    assert_eq!(r.page_index(), 0);
    r.find("hit".into()).unwrap();
    r.key(Char('n')).unwrap();
    assert_eq!(r.search_status().as_deref(), Some("2/2"));
    assert_eq!(r.page_index(), 0);
    r.find(String::new()).unwrap();
    r.key(Char('n')).unwrap();
    assert_eq!(r.page_index(), 1);
}

#[test]
fn spreads_cover_every_line_once_including_partial_last_page() {
    let mut r = document((0..17).map(|i| format!("line {i}\n")).collect());
    r.layout(40, 4, 2);
    let mut seen = vec![];
    for expected in [0, 2, 4] {
        assert_eq!(r.page_index(), expected);
        for page in expected..(expected + 2).min(r.page_count()) {
            seen.extend(r.page_lines(page));
        }
        r.key(PageDown).unwrap();
    }
    assert_eq!(seen, (0..17).collect::<Vec<_>>());
    assert_eq!(r.page_index(), 4);
    r.key(PageUp).unwrap();
    assert_eq!(r.page_index(), 2);
}

#[test]
fn chapter_jump_survives_changing_width_and_closing_sidebar() {
    let mut r = document(format!(
        "# First\n{}\n# Second\nNext",
        "some words ".repeat(40)
    ));
    r.layout(40, 5, 2);
    r.key(Char('c')).unwrap();
    r.layout(24, 5, 1);
    r.key(Down).unwrap();
    r.key(Enter).unwrap();
    assert_eq!(r.sidebar, None);
    let saved = r.offset();
    r.layout(40, 5, 2);
    assert_eq!(r.offset(), saved);
    assert_eq!(r.line(r.pos).1, "# Second");
    assert!(r.page_lines(r.page_index()).contains(&r.pos));
}

#[test]
fn resumes_on_the_same_paragraph_after_resize() {
    let text =
        "First paragraph with enough words to span several rows.\n\n第二章\nA final sentence.";
    let mut r = Reader::new(
        "Book".into(),
        None,
        PathBuf::new(),
        Content::Text(text.into()),
        0,
        22,
        false,
    )
    .unwrap();
    r.layout(22, 20, 1);
    r.find("第二章".into()).unwrap();
    let saved = r.offset();
    assert_eq!(saved, text.find("第二章").unwrap());
    r.reflow(80, saved);
    assert_eq!(r.line(r.pos).1, "第二章");
}
