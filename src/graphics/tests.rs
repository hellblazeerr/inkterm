use super::*;
use ratatui::{Terminal, backend::TestBackend};

#[test]
fn kitty_covers_fit_without_rounding_to_whole_cells() {
    let mut terminal = Terminal::new(TestBackend::new(17, 8)).unwrap();
    let mut art = Art::new();
    art.kitty = true;
    art.cell = (11, 21);
    let cover = Arc::new(DynamicImage::new_rgb8(200, 300));
    terminal
        .draw(|frame| art.draw_cover(frame, frame.area(), &cover))
        .unwrap();
    let command = &art.frame[0].command;
    assert!(command.contains("s=112,v=168,"));
    assert!(!command.contains(",c=") && !command.contains(",r="));
}

#[test]
fn inline_cache_distinguishes_scans_with_identical_margins() {
    let mut terminal = Terminal::new(TestBackend::new(20, 10)).unwrap();
    let mut art = Art::new();
    art.kitty = true;
    let blank = Arc::new(DynamicImage::new_rgb8(100, 100));
    let mut marked = blank.as_ref().clone();
    marked
        .as_mut_rgb8()
        .unwrap()
        .put_pixel(50, 50, image::Rgb([255; 3]));
    let marked = Arc::new(marked);
    let mut render = |image: &Arc<DynamicImage>| {
        terminal
            .draw(|frame| art.draw_cover(frame, frame.area(), image))
            .unwrap();
        std::mem::swap(&mut art.frame, &mut art.sent);
        art.frame.clear();
        art.sent[0].command.clone()
    };
    let first = render(&blank);
    assert!(Rc::ptr_eq(&first, &render(&blank)));
    assert_ne!(first, render(&marked));
}
