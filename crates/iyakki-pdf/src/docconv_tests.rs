use super::*;
use crate::write::PdfImage;
use iyakki_web::doc as d;

fn span(t: &str) -> d::Span {
    d::Span { text: t.into(), style: Default::default(), link: None, control: None, image: None, inline: None }
}

fn para(t: &str) -> d::Block {
    d::Block::Text(d::TextBlock { spans: vec![span(t)], ..Default::default() })
}

fn no_images(_: usize) -> Option<PdfImage> {
    None
}

#[test]
fn a_title_becomes_the_first_heading_unless_the_page_already_starts_with_it() {
    let doc = d::Doc { title: "  Report  ".into(), blocks: vec![para("Body")], ..Default::default() };
    assert_eq!(blocks_from_doc(&doc, &no_images), vec![Block::Heading(1, "Report".into()), Block::Para("Body".into())]);

    let heading = d::Block::Text(d::TextBlock { level: 1, spans: vec![span("Report")], ..Default::default() });
    let same = d::Doc { title: "Report".into(), blocks: vec![heading], ..Default::default() };
    assert_eq!(blocks_from_doc(&same, &no_images), vec![Block::Heading(1, "Report".into())]);
}

#[test]
fn list_items_quotes_blank_text_rules_and_code_map_to_their_blocks() {
    let item = d::Block::Text(d::TextBlock { indent: 2, marker: "•".into(), spans: vec![span("item")], ..Default::default() });
    let quote = d::Block::Text(d::TextBlock { quote: true, spans: vec![span("said")], ..Default::default() });
    let blank = d::Block::Text(d::TextBlock { spans: vec![span("   ")], ..Default::default() });
    let doc = d::Doc { blocks: vec![item, quote, blank, d::Block::Rule, d::Block::Pre("  code  \n".into())], ..Default::default() };
    assert_eq!(
        blocks_from_doc(&doc, &no_images),
        vec![Block::Bullet(1, "•".into(), "item".into()), Block::Quote("said".into()), Block::Rule, Block::Code("  code".into())]
    );
}

#[test]
fn a_picture_reference_is_emitted_before_the_text_of_its_block() {
    let mut s = span("");
    s.image = Some(0);
    let doc = d::Doc { blocks: vec![d::Block::Text(d::TextBlock { spans: vec![s], ..Default::default() })], ..Default::default() };
    let pic = PdfImage { w: 1, h: 1, rgb: vec![1, 2, 3], alpha: None };
    let out = blocks_from_doc(&doc, &|i| if i == 0 { Some(pic.clone()) } else { None });
    assert_eq!(out, vec![Block::Image(pic)]);
}
