//! Office files read as grounding: a Word document, an Excel workbook, and a PowerPoint deck,
//! each made here as the smallest package its application writes, read back as the text the
//! model is given.

use scaena_sources::{Kind, read};
use std::io::{Cursor, Write};
use zip::write::SimpleFileOptions;

/// A package of `parts`, each a path and its XML.
fn package(parts: &[(&str, &str)]) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (path, xml) in parts {
        zip.start_file(*path, SimpleFileOptions::default()).unwrap();
        zip.write_all(xml.as_bytes()).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

const CORE: &str = r#"<?xml version="1.0"?><cp:coreProperties xmlns:cp="c" xmlns:dc="d"><dc:title>Tidewater Q3</dc:title></cp:coreProperties>"#;

#[test]
fn a_word_document_reads_with_its_headings_lists_and_tables() {
    let document = r#"<?xml version="1.0" encoding="UTF-8"?>
<w:document xmlns:w="w"><w:body>
  <w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:r><w:t>Results</w:t></w:r></w:p>
  <w:p><w:r><w:t xml:space="preserve">Revenue grew </w:t></w:r><w:r><w:rPr><w:b/></w:rPr><w:t>41%</w:t></w:r><w:del><w:r><w:delText>39%</w:delText></w:r></w:del><w:r><w:t>.</w:t></w:r></w:p>
  <w:p><w:pPr><w:numPr><w:ilvl w:val="0"/></w:numPr></w:pPr><w:r><w:t>Four ports</w:t></w:r></w:p>
  <w:tbl><w:tr><w:tc><w:p><w:r><w:t>Port</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>Share</w:t></w:r></w:p></w:tc></w:tr>
         <w:tr><w:tc><w:p><w:r><w:t>Houston</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>41%</w:t></w:r></w:p></w:tc></w:tr></w:tbl>
  <w:sdt><w:sdtContent><w:p><w:r><w:t>In a control</w:t></w:r></w:p></w:sdtContent></w:sdt>
</w:body></w:document>"#;
    let docx = package(&[("word/document.xml", document), ("docProps/core.xml", CORE)]);
    let s = read("q3.docx", &docx).unwrap();
    assert_eq!(s.kind, Kind::Word);
    assert_eq!(
        s.text,
        "# Tidewater Q3\n# Results\nRevenue grew 41%.\n- Four ports\nPort\tShare\nHouston\t41%\n\nIn a control"
    );
}

#[test]
fn a_word_document_keeps_only_the_current_text_of_a_revision() {
    let document = r#"<w:document xmlns:w="w"><w:body>
  <w:p><w:moveFrom w:id="1"><w:r><w:t>Forecast</w:t></w:r></w:moveFrom></w:p>
  <w:p><w:ins w:id="2"><w:r><w:t>Updated </w:t></w:r></w:ins>
       <w:moveTo w:id="3"><w:r><w:t>Forecast</w:t></w:r></w:moveTo></w:p>
  <w:tbl>
    <w:tr><w:trPr><w:del w:id="4"/></w:trPr><w:tc><w:p><w:r><w:t>10%</w:t></w:r></w:p></w:tc></w:tr>
    <w:tr><w:tc><w:p><w:r><w:t>Q4</w:t></w:r></w:p></w:tc>
          <w:tc><w:tcPr><w:cellDel w:id="5"/></w:tcPr><w:p><w:r><w:t>20%</w:t></w:r></w:p></w:tc>
          <w:tc><w:p><w:r><w:t>30%</w:t></w:r></w:p></w:tc></w:tr>
  </w:tbl>
</w:body></w:document>"#;
    let docx = package(&[("word/document.xml", document)]);
    assert_eq!(read("revised.docx", &docx).unwrap().text, "Updated Forecast\nQ4\t30%");
}

#[test]
fn a_workbook_reads_each_sheet_under_its_name() {
    let workbook = r#"<workbook xmlns="m" xmlns:r="r"><sheets>
  <sheet name="Revenue" sheetId="1" r:id="rId1"/><sheet name="Empty" sheetId="2" r:id="rId2"/></sheets></workbook>"#;
    let rels = r#"<Relationships xmlns="p">
  <Relationship Id="rId1" Type="http://schemas/worksheet" Target="worksheets/sheet1.xml"/>
  <Relationship Id="rId2" Type="http://schemas/worksheet" Target="/xl/worksheets/sheet2.xml"/></Relationships>"#;
    let strings =
        r#"<sst xmlns="m"><si><t>Quarter</t></si><si><t>Revenue</t></si><si><r><t>Q</t></r><r><t>1</t></r></si></sst>"#;
    let sheet = r#"<worksheet xmlns="m"><sheetData>
  <row r="1"><c r="A1" t="s"><v>0</v></c><c r="B1" t="s"><v>1</v></c></row>
  <row r="2"><c r="A2" t="s"><v>2</v></c><c r="C2"><v>12.5</v></c></row>
  <row r="3"><c r="A3" t="inlineStr"><is><t>Q2</t></is></c><c r="B3" t="b"><v>1</v></c></row>
</sheetData></worksheet>"#;
    let empty = r#"<worksheet xmlns="m"><sheetData/></worksheet>"#;
    let xlsx = package(&[
        ("xl/workbook.xml", workbook),
        ("xl/_rels/workbook.xml.rels", rels),
        ("xl/sharedStrings.xml", strings),
        ("xl/worksheets/sheet1.xml", sheet),
        ("xl/worksheets/sheet2.xml", empty),
    ]);
    let s = read("revenue.xlsx", &xlsx).unwrap();
    assert_eq!(s.kind, Kind::Sheets);
    assert_eq!(s.sheets.len(), 2);
    assert_eq!(s.sheets[0].rows, vec![vec!["Quarter", "Revenue"], vec!["Q1", "", "12.5"], vec!["Q2", "TRUE"]]);
    assert_eq!(s.text, "## Sheet: Revenue\nQuarter\tRevenue\nQ1\t\t12.5\nQ2\tTRUE");

    let flags = r#"<worksheet><sheetData><row>
      <c t="b"><f>A2&gt;0</f></c><c t="b"><v>0</v></c><c t="b"><v>1</v></c>
      <c t="b"><v>true</v></c><c t="b"><v>unknown</v></c><c t="b"><v/></c>
    </row></sheetData></worksheet>"#;
    let book = package(&[
        ("xl/workbook.xml", workbook),
        ("xl/_rels/workbook.xml.rels", rels),
        ("xl/worksheets/sheet1.xml", flags),
    ]);
    let flags = read("flags.xlsx", &book).unwrap();
    assert_eq!(flags.sheets[0].rows[0], ["", "FALSE", "TRUE", "TRUE", "unknown"]);
    assert_eq!(flags.text, "## Sheet: Revenue\n\tFALSE\tTRUE\tTRUE\tunknown");

    for broken in ["xl/worksheets/sheet2.xml", "xl/sharedStrings.xml"] {
        let book = package(&[
            ("xl/workbook.xml", workbook),
            ("xl/_rels/workbook.xml.rels", rels),
            ("xl/worksheets/sheet1.xml", "<worksheet><sheetData><row><c><v>42</v></c></row></sheetData></worksheet>"),
            (broken, "<unfinished>"),
        ]);
        let Err(why) = read("sales.xlsx", &book) else { panic!("silently skipped {broken}") };
        let why = why.to_string();
        assert!(why.contains(broken) && why.contains("not XML"), "{why}");
    }
}

#[test]
fn an_unresolved_shared_string_is_not_a_blank_heading() {
    let workbook = r#"<workbook xmlns:r="r"><sheets><sheet name="Sales" r:id="s"/></sheets></workbook>"#;
    let rels = r#"<Relationships><Relationship Id="s" Target="sheet.xml"/></Relationships>"#;
    let book = |index: &str| {
        let sheet = format!(
            r#"<worksheet><sheetData>
              <row><c r="A1" t="s"><v>{index}</v></c><c t="s"><v>0</v></c></row>
              <row><c><v>12</v></c><c><v>34</v></c></row>
            </sheetData></worksheet>"#
        );
        package(&[
            ("xl/workbook.xml", workbook),
            ("xl/_rels/workbook.xml.rels", rels),
            ("xl/sharedStrings.xml", "<sst><si><t>Sales</t></si></sst>"),
            ("xl/sheet.xml", &sheet),
        ])
    };
    for index in ["1", "bad"] {
        let Err(why) = read("sales.xlsx", &book(index)) else { panic!("missing heading silently imported") };
        let why = why.to_string();
        assert!(why.contains("A1") && why.contains("shared string"), "{why}");
    }
    assert_eq!(read("sales.xlsx", &book("")).unwrap().sheets[0].rows[0], ["", "Sales"]);
}

/// Sheets that all name one part read it once, so a workbook cannot read one dense part again
/// for each sheet that names it (lift-up 20261110 SEC-2).
#[test]
fn a_part_named_by_many_sheets_is_read_once() {
    let sheets: String = (1..=16).map(|i| format!(r#"<sheet name="S{i}" sheetId="{i}" r:id="rId1"/>"#)).collect();
    let workbook = format!(r#"<workbook xmlns="m" xmlns:r="r"><sheets>{sheets}</sheets></workbook>"#);
    let rels = r#"<Relationships xmlns="p">
  <Relationship Id="rId1" Type="http://schemas/worksheet" Target="worksheets/sheet1.xml"/></Relationships>"#;
    let sheet = r#"<worksheet xmlns="m"><sheetData>
  <row r="1"><c r="A1" t="inlineStr"><is><t>Quarter</t></is></c></row>
  <row r="2"><c r="A2" t="inlineStr"><is><t>Q1</t></is></c></row>
</sheetData></worksheet>"#;
    let xlsx = package(&[
        ("xl/workbook.xml", workbook.as_str()),
        ("xl/_rels/workbook.xml.rels", rels),
        ("xl/worksheets/sheet1.xml", sheet),
    ]);
    let s = read("one.xlsx", &xlsx).unwrap();
    assert_eq!(s.sheets.len(), 1, "{:?}", s.sheets.iter().map(|s| &s.name).collect::<Vec<_>>());
    assert_eq!(s.sheets[0].name, "S1");
}

#[test]
fn a_deck_reads_its_slides_notes_charts_and_sections() {
    let presentation = r#"<p:presentation xmlns:p="p" xmlns:r="r" xmlns:p14="p14">
  <p:sldIdLst><p:sldId id="256" r:id="rId2"/><p:sldId id="257" r:id="rId3"/></p:sldIdLst>
  <p:extLst><p:ext uri="x"><p14:sectionLst><p14:section name="Proof"><p14:sldIdLst><p14:sldId id="257"/></p14:sldIdLst></p14:section></p14:sectionLst></p:ext></p:extLst>
</p:presentation>"#;
    let rels = r#"<Relationships xmlns="p">
  <Relationship Id="rId2" Type="http://schemas/slide" Target="slides/slide1.xml"/>
  <Relationship Id="rId3" Type="http://schemas/slide" Target="slides/slide2.xml"/></Relationships>"#;
    let slide = |title: &str, body: &str, extra: &str| {
        format!(
            r#"<p:sld xmlns:p="p" xmlns:a="a" xmlns:r="r" xmlns:c="c"><p:cSld><p:spTree>
  <p:sp><p:nvSpPr><p:nvPr><p:ph type="title"/></p:nvPr></p:nvSpPr><p:txBody><a:p><a:r><a:t>{title}</a:t></a:r></a:p></p:txBody></p:sp>
  <p:grpSp><p:sp><p:nvSpPr><p:nvPr><p:ph idx="1"/></p:nvPr></p:nvSpPr><p:txBody><a:p><a:r><a:t>{body}</a:t></a:r></a:p><a:p><a:r><a:t> </a:t></a:r></a:p></p:txBody></p:sp></p:grpSp>
  {extra}
</p:spTree></p:cSld></p:sld>"#
        )
    };
    let table = r#"<p:grpSp><p:graphicFrame><a:graphic><a:graphicData><a:tbl>
  <a:tr><a:tc><a:txBody><a:p><a:r><a:t>Port</a:t></a:r></a:p></a:txBody></a:tc>
        <a:tc/><a:tc><a:txBody><a:p><a:r><a:t>Share</a:t></a:r></a:p></a:txBody></a:tc></a:tr>
  <a:tr><a:tc><a:txBody><a:p><a:r><a:t>New</a:t></a:r></a:p><a:p><a:r><a:t>York</a:t></a:r></a:p></a:txBody></a:tc>
        <a:tc/><a:tc><a:txBody><a:p><a:r><a:t>17%</a:t></a:r></a:p></a:txBody></a:tc></a:tr>
</a:tbl></a:graphicData></a:graphic></p:graphicFrame></p:grpSp>"#;
    let one = slide("Shipping's carbon bill", "3% of global CO2", table);
    let frame = r#"<p:graphicFrame><a:graphic><a:graphicData><c:chart r:id="rId9"/></a:graphicData></a:graphic></p:graphicFrame>"#;
    let two = slide("Revenue tripled", "Four ports live", frame);
    let two_rels = r#"<Relationships xmlns="p">
  <Relationship Id="rId9" Type="http://schemas/chart" Target="../charts/chart1.xml"/>
  <Relationship Id="rId7" Type="http://schemas/notesSlide" Target="../notesSlides/notesSlide2.xml"/></Relationships>"#;
    let chart = r#"<c:chartSpace xmlns:c="c" xmlns:a="a"><c:chart>
  <c:title><c:tx><c:rich><a:p><a:r><a:t>Revenue ($M)</a:t></a:r></a:p></c:rich></c:tx></c:title>
  <c:plotArea><c:barChart><c:ser>
    <c:tx><c:strRef><c:strCache><c:pt idx="0"><c:v>Revenue</c:v></c:pt></c:strCache></c:strRef></c:tx>
    <c:cat><c:strRef><c:strCache><c:pt idx="0"><c:v>2024</c:v></c:pt><c:pt idx="1"><c:v>2025</c:v></c:pt><c:pt idx="2"><c:v>2026</c:v></c:pt></c:strCache></c:strRef></c:cat>
    <c:val><c:numRef><c:numCache><c:formatCode>$#,##0.0</c:formatCode><c:pt idx="0"><c:v>0.4</c:v></c:pt><c:pt idx="2"><c:v>4.1</c:v></c:pt></c:numCache></c:numRef></c:val>
  </c:ser></c:barChart></c:plotArea></c:chart></c:chartSpace>"#;
    let notes = r#"<p:notes xmlns:p="p" xmlns:a="a"><p:cSld><p:spTree>
  <p:sp><p:nvSpPr><p:nvPr><p:ph type="sldImg"/></p:nvPr></p:nvSpPr></p:sp>
  <p:sp><p:nvSpPr><p:nvPr><p:ph type="body" idx="1"/></p:nvPr></p:nvSpPr><p:txBody><a:p><a:r><a:t>Pause on the jump.</a:t></a:r></a:p></p:txBody></p:sp>
  <p:sp><p:nvSpPr><p:nvPr><p:ph type="sldNum"/></p:nvPr></p:nvSpPr><p:txBody><a:p><a:r><a:t>2</a:t></a:r></a:p></p:txBody></p:sp>
</p:spTree></p:cSld></p:notes>"#;
    let pptx = package(&[
        ("ppt/presentation.xml", presentation),
        ("ppt/_rels/presentation.xml.rels", rels),
        ("ppt/slides/slide1.xml", &one),
        ("ppt/slides/slide2.xml", &two),
        ("ppt/slides/_rels/slide2.xml.rels", two_rels),
        ("ppt/charts/chart1.xml", chart),
        ("ppt/notesSlides/notesSlide2.xml", notes),
        ("docProps/core.xml", CORE),
    ]);
    let s = read("pitch.pptx", &pptx).unwrap();
    assert_eq!(s.kind, Kind::Slides);
    assert_eq!(
        s.text,
        "# Tidewater Q3\n\n## Slide 1: Shipping's carbon bill\n3% of global CO2\nPort\t\tShare\nNew York\t\t17%\n\n# Section: Proof\n\n## Slide 2: Revenue tripled\nFour ports live\nChart \"Revenue ($M)\" (bar):\n  Revenue [$#,##0.0]: 2024=0.4, 2025=\u{2014}, 2026=4.1\nSpeaker notes: Pause on the jump."
    );
    assert!(s.sheets.is_empty());
    // The same categories and numbers can be written directly rather than in a reference cache.
    let literal = chart
        .replace("<c:cat><c:strRef><c:strCache>", "<c:cat><c:strLit>")
        .replace("</c:strCache></c:strRef></c:cat>", "</c:strLit></c:cat>")
        .replace("<c:numRef><c:numCache>", "<c:numLit>")
        .replace("</c:numCache></c:numRef>", "</c:numLit>");
    let transcribed = |xml: &str| {
        let part = scaena_sources::xml::parse(xml).unwrap();
        scaena_sources::pptx::chart_text(&scaena_sources::pptx::chart(&part).unwrap())
    };
    assert_eq!(transcribed(&literal), transcribed(chart));
    // A missing relationship leaves a hole, not a new number for the next slide.
    let partial = package(&[
        ("ppt/presentation.xml", presentation),
        ("ppt/_rels/presentation.xml.rels", &rels.replace("rId2", "lost")),
        ("ppt/slides/slide2.xml", &two),
    ]);
    assert_eq!(
        read("partial.pptx", &partial).unwrap().text,
        "## Slide 1\n\n# Section: Proof\n\n## Slide 2: Revenue tripled\nFour ports live"
    );
    let empty = package(&[("ppt/presentation.xml", presentation)]);
    assert!(read("empty.pptx", &empty).unwrap_err().to_string().contains("no slides"));
    // No slide of it is a slide of the deck: only these words reach the model.
    assert!(read("pitch.pptx", b"not a zip").is_err());
}

#[test]
fn a_cell_or_a_point_indexed_past_what_a_file_can_hold_allocates_nothing() {
    // One attribute in a file dropped in: a cell past XFD is a workbook no application wrote.
    let workbook =
        r#"<workbook xmlns="m" xmlns:r="r"><sheets><sheet name="S" sheetId="1" r:id="rId1"/></sheets></workbook>"#;
    let rels = r#"<Relationships xmlns="p"><Relationship Id="rId1" Type="http://schemas/worksheet" Target="worksheets/sheet1.xml"/></Relationships>"#;
    let sheet = r#"<worksheet xmlns="m"><sheetData><row r="1"><c r="A1"><v>1</v></c><c r="ZZZZZZ1"><v>2</v></c></row></sheetData></worksheet>"#;
    let xlsx = package(&[
        ("xl/workbook.xml", workbook),
        ("xl/_rels/workbook.xml.rels", rels),
        ("xl/worksheets/sheet1.xml", sheet),
    ]);
    let err = read("crafted.xlsx", &xlsx).unwrap_err().to_string();
    assert!(err.contains("ZZZZZZ1") && err.contains("XFD"), "{err}");

    // A chart's point indexed past any series a deck plots is left out; the rest read.
    let presentation = r#"<p:presentation xmlns:p="p" xmlns:r="r"><p:sldIdLst><p:sldId id="256" r:id="rId2"/></p:sldIdLst></p:presentation>"#;
    let rels = r#"<Relationships xmlns="p"><Relationship Id="rId2" Type="http://schemas/slide" Target="slides/slide1.xml"/></Relationships>"#;
    let slide = r#"<p:sld xmlns:p="p" xmlns:a="a" xmlns:r="r" xmlns:c="c"><p:cSld><p:spTree>
  <p:graphicFrame><a:graphic><a:graphicData><c:chart r:id="rId9"/></a:graphicData></a:graphic></p:graphicFrame>
</p:spTree></p:cSld></p:sld>"#;
    let slide_rels = r#"<Relationships xmlns="p"><Relationship Id="rId9" Type="http://schemas/chart" Target="../charts/chart1.xml"/></Relationships>"#;
    let chart = r#"<c:chartSpace xmlns:c="c"><c:chart><c:plotArea><c:barChart><c:ser>
    <c:cat><c:strRef><c:strCache><c:pt idx="0"><c:v>2025</c:v></c:pt><c:pt idx="9999999999"><c:v>2026</c:v></c:pt></c:strCache></c:strRef></c:cat>
    <c:val><c:numRef><c:numCache><c:pt idx="0"><c:v>4</c:v></c:pt><c:pt idx="9999999999"><c:v>5</c:v></c:pt></c:numCache></c:numRef></c:val>
  </c:ser></c:barChart></c:plotArea></c:chart></c:chartSpace>"#;
    let pptx = package(&[
        ("ppt/presentation.xml", presentation),
        ("ppt/_rels/presentation.xml.rels", rels),
        ("ppt/slides/slide1.xml", slide),
        ("ppt/slides/_rels/slide1.xml.rels", slide_rels),
        ("ppt/charts/chart1.xml", chart),
    ]);
    let s = read("crafted.pptx", &pptx).unwrap();
    assert!(s.text.contains("2025=4") && !s.text.contains("2026"), "{}", s.text);
}

/// A Word document or a slide nested far past what Office writes is refused, naming the part,
/// not read until the stack overflows (the 20261024 plan's STAB-2): From a prompt, `scaena
/// generate --source`, and the Mac's prompt window each read what they are handed.
#[test]
fn a_document_nested_too_deep_is_refused_not_overflowed() {
    let deep = 200_000;
    let nested = format!("{}<w:t>x</w:t>{}", "<w:r>".repeat(deep), "</w:r>".repeat(deep));
    let document = format!(r#"<w:document xmlns:w="w"><w:body><w:p>{nested}</w:p></w:body></w:document>"#);
    let docx = package(&[("word/document.xml", &document)]);
    let refused = read("deep.docx", &docx).unwrap_err().to_string();
    assert!(
        refused.contains("word/document.xml does not read") && refused.contains("nested more than 256 deep"),
        "{refused}"
    );
    // A slide nested so: the deck reads, that slide by its number alone.
    let presentation = r#"<p:presentation xmlns:p="p" xmlns:r="r"><p:sldIdLst><p:sldId id="256" r:id="rId1"/></p:sldIdLst></p:presentation>"#;
    let rels = r#"<Relationships xmlns="x"><Relationship Id="rId1" Type="http://schemas/slide" Target="slides/slide1.xml"/></Relationships>"#;
    let slide = format!(
        r#"<p:sld xmlns:p="p" xmlns:a="a">{}<a:t>x</a:t>{}</p:sld>"#,
        "<a:p>".repeat(deep),
        "</a:p>".repeat(deep)
    );
    let pptx = package(&[
        ("ppt/presentation.xml", presentation),
        ("ppt/_rels/presentation.xml.rels", rels),
        ("ppt/slides/slide1.xml", &slide),
    ]);
    let read = read("deep.pptx", &pptx).unwrap();
    assert_eq!(read.text.trim(), "## Slide 1", "{}", read.text);
}

/// A Word document whose text unpacks past what a part is read to, a bomb of spaces deflated to a
/// fraction of a megabyte, is refused, naming the part (the 20261024 plan's SEC-1, for sources).
#[test]
fn a_word_document_that_unpacks_past_a_part_is_refused() {
    let body = " ".repeat((64 << 20) + 1);
    let document =
        format!(r#"<w:document xmlns:w="w"><w:body><w:p><w:r><w:t>x</w:t></w:r></w:p>{body}</w:body></w:document>"#);
    let docx = package(&[("word/document.xml", &document)]);
    assert!(docx.len() < 1 << 20, "{} bytes", docx.len());
    let refused = read("bomb.docx", &docx).unwrap_err().to_string();
    assert!(refused.contains("its word/document.xml unpacks past 67108864 bytes"), "{refused}");
}
