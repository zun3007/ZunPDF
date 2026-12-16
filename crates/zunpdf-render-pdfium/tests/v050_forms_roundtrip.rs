use std::path::Path;
use std::path::PathBuf;

use lopdf::{Dictionary, Document, Object};
use pdfium_render::prelude::*;
use zunpdf_core::{FormFieldInfo, FormFieldKind, FormFieldUpdate};
use zunpdf_render_pdfium::bind_pdfium;
use zunpdf_render_pdfium::forms::{fill_form_fields, list_form_fields};

fn sample_path(rel: &str) -> Option<PathBuf> {
    let mut cur = std::env::current_dir().ok()?;
    loop {
        let p = cur.join("samples").join(rel);
        if p.is_file() {
            return Some(p);
        }
        if !cur.pop() {
            return None;
        }
    }
}

#[test]
fn lists_and_fills_real_acroform_samples_with_vietnamese_and_flatten() {
    let Ok(pdfium) = bind_pdfium() else {
        return;
    };
    if let Some(libre) = sample_path("02-forms-acroform-and-xfa/libreoffice-form.pdf") {
        let fields = list_form_fields(&pdfium, &libre, None).expect("list libreoffice form");
        assert_ne!(fields, [] as [FormFieldInfo; 0]);

        let dir = std::env::temp_dir().join(format!("zunpdf_form_test_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let filled = dir.join("filled.pdf");
        let flat = dir.join("flattened.pdf");

        let updates: Vec<FormFieldUpdate> = fields
            .iter()
            .filter(|f| !f.read_only)
            .take(4)
            .map(|f| match f.kind {
                FormFieldKind::Checkbox => FormFieldUpdate {
                    name: f.name.clone(),
                    value: "Yes".to_string(),
                    checked: true,
                },
                FormFieldKind::Dropdown | FormFieldKind::ListBox => FormFieldUpdate {
                    name: f.name.clone(),
                    value: f.options.first().cloned().unwrap_or_default(),
                    checked: true,
                },
                _ => FormFieldUpdate {
                    name: f.name.clone(),
                    value: "Nguyễn Văn An".to_string(),
                    checked: false,
                },
            })
            .collect();

        let rep =
            fill_form_fields(&pdfium, &libre, None, &updates, false, &filled).expect("fill form");
        assert!(rep.fields_updated > 0);
        let reopened = list_form_fields(&pdfium, &filled, None).expect("relist filled");
        assert!(
            reopened
                .iter()
                .any(|f| f.value.contains("Nguyễn Văn An") || f.checked)
        );

        let flat_rep =
            fill_form_fields(&pdfium, &filled, None, &[], true, &flat).expect("flatten form");
        assert!(flat_rep.flattened);
        let post_flat = list_form_fields(&pdfium, &flat, None).expect("relist flat");
        assert_eq!(post_flat, [] as [FormFieldInfo; 0]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    if let Some(f1040) = sample_path("02-forms-acroform-and-xfa/irs-f1040-acroform.pdf") {
        let fields = list_form_fields(&pdfium, &f1040, None).expect("list irs f1040");
        assert!(fields.len() > 20);
    }
}

fn make_radio_ap(doc: &mut Document, export_name: &str) -> Object {
    let on_stream = lopdf::Stream::new(Dictionary::new(), Vec::new());
    let off_stream = lopdf::Stream::new(Dictionary::new(), Vec::new());
    let on_id = doc.add_object(Object::Stream(on_stream));
    let off_id = doc.add_object(Object::Stream(off_stream));
    let mut n_dict = Dictionary::new();
    n_dict.set(export_name, Object::Reference(on_id));
    n_dict.set("Off", Object::Reference(off_id));
    let mut ap_dict = Dictionary::new();
    ap_dict.set("N", Object::Dictionary(n_dict));
    Object::Dictionary(ap_dict)
}

fn build_indirect_radio_sample(pdfium: &Pdfium, src: &Path) {
    let mut base = pdfium.create_new_pdf().expect("create pdf");
    {
        let _ = base
            .pages_mut()
            .create_page_at_start(PdfPagePaperSize::a4())
            .expect("a4 page");
    }
    base.save_to_file(src).expect("save base");
    drop(base);

    let mut cos = Document::load(src).expect("load cos");
    let page_id = *cos.get_pages().get(&1).expect("page 1");

    let mut w1 = Dictionary::new();
    w1.set("Type", Object::Name(b"Annot".to_vec()));
    w1.set("Subtype", Object::Name(b"Widget".to_vec()));
    w1.set(
        "Rect",
        Object::Array(vec![50.into(), 700.into(), 70.into(), 720.into()]),
    );
    w1.set("P", Object::Reference(page_id));
    w1.set("AS", Object::Name(b"Off".to_vec()));
    let ap1 = make_radio_ap(&mut cos, "ChoiceA");
    w1.set("AP", ap1);
    let w1_id = cos.add_object(Object::Dictionary(w1));

    let mut w2 = Dictionary::new();
    w2.set("Type", Object::Name(b"Annot".to_vec()));
    w2.set("Subtype", Object::Name(b"Widget".to_vec()));
    w2.set(
        "Rect",
        Object::Array(vec![90.into(), 700.into(), 110.into(), 720.into()]),
    );
    w2.set("P", Object::Reference(page_id));
    w2.set("AS", Object::Name(b"Off".to_vec()));
    let ap2 = make_radio_ap(&mut cos, "ChoiceB");
    w2.set("AP", ap2);
    let w2_id = cos.add_object(Object::Dictionary(w2));

    let mut group = Dictionary::new();
    group.set("FT", Object::Name(b"Btn".to_vec()));
    group.set("Ff", Object::Integer(1 << 15));
    group.set("T", Object::string_literal("PayMode"));
    group.set("V", Object::Name(b"Off".to_vec()));
    group.set(
        "Kids",
        Object::Array(vec![Object::Reference(w1_id), Object::Reference(w2_id)]),
    );
    let group_id = cos.add_object(Object::Dictionary(group));
    for wid in [w1_id, w2_id] {
        if let Ok(Object::Dictionary(d)) = cos.get_object_mut(wid) {
            d.set("Parent", Object::Reference(group_id));
        }
    }
    if let Ok(Object::Dictionary(pdict)) = cos.get_object_mut(page_id) {
        pdict.set(
            "Annots",
            Object::Array(vec![Object::Reference(w1_id), Object::Reference(w2_id)]),
        );
    }
    let fields_arr_id = cos.add_object(Object::Array(vec![Object::Reference(group_id)]));
    let mut acro = Dictionary::new();
    acro.set("Fields", Object::Reference(fields_arr_id));
    let acro_id = cos.add_object(Object::Dictionary(acro));
    if let Ok(cat) = cos.catalog_mut() {
        cat.set("AcroForm", Object::Reference(acro_id));
    }
    cos.save(src).expect("save indirect radio pdf");
}

#[test]
fn fills_indirect_acroform_fields_and_preserves_radio_widget_selection() {
    let Ok(pdfium) = bind_pdfium() else {
        return;
    };
    let dir = std::env::temp_dir().join(format!("zunpdf_form_indirect_{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let src = dir.join("radio_indirect.pdf");
    let dst = dir.join("radio_filled.pdf");
    build_indirect_radio_sample(&pdfium, &src);

    // Send checked ChoiceB followed by unchecked ChoiceA sharing the same field name.
    let updates = vec![
        FormFieldUpdate {
            name: "PayMode".to_string(),
            value: "ChoiceB".to_string(),
            checked: true,
        },
        FormFieldUpdate {
            name: "PayMode".to_string(),
            value: "ChoiceA".to_string(),
            checked: false,
        },
    ];
    let rep = fill_form_fields(&pdfium, &src, None, &updates, false, &dst)
        .expect("fill indirect radio form");
    assert_eq!(rep.fields_updated, 1);

    let out_cos = Document::load(&dst).expect("reload filled");
    let out_acro_id = out_cos
        .catalog()
        .unwrap()
        .get(b"AcroForm")
        .unwrap()
        .as_reference()
        .unwrap();
    let out_fields_id = out_cos
        .get_dictionary(out_acro_id)
        .unwrap()
        .get(b"Fields")
        .unwrap()
        .as_reference()
        .unwrap();
    let Object::Array(root_arr) = out_cos.get_object(out_fields_id).unwrap() else {
        panic!("missing indirect Fields array");
    };
    let out_group = out_cos
        .get_dictionary(root_arr[0].as_reference().unwrap())
        .unwrap();
    assert_eq!(
        out_group.get(b"V").unwrap(),
        &Object::Name(b"ChoiceB".to_vec())
    );
    let Object::Array(kids) = out_group.get(b"Kids").unwrap() else {
        panic!("missing Kids");
    };
    let d1 = out_cos
        .get_dictionary(kids[0].as_reference().unwrap())
        .unwrap();
    let d2 = out_cos
        .get_dictionary(kids[1].as_reference().unwrap())
        .unwrap();
    assert_eq!(d1.get(b"AS").unwrap(), &Object::Name(b"Off".to_vec()));
    assert_eq!(d2.get(b"AS").unwrap(), &Object::Name(b"ChoiceB".to_vec()));
    let _ = std::fs::remove_dir_all(&dir);
}
