//! `zunpdf` command-line entrypoint dispatching subcommands to `ZunPDF` Core & `PDFium`.

mod cli;
mod commands;
mod commands_office;
mod commands_phase3;

use std::path::PathBuf;
use std::process::ExitCode;

use clap::Parser;
use zunpdf_core::{
    AddonId, CertificateSourceKind, DigitalSignRequest, OcrOptions, PageNumberOptions,
    PrintOptions, PrintPageSubset, ProtectOptions, StampPlacement, WatermarkOptions, ZunError,
};

use crate::cli::{AddonArg, Cli, Commands, FormsSubcommand};

fn dispatch(cli: Cli) -> zunpdf_core::ZunResult<()> {
    match cli.command {
        Commands::Info {
            file,
            password,
            json,
        } => commands::run_info(&file, password.as_deref(), json),
        Commands::Render {
            file,
            pages,
            dpi,
            out,
            password,
        } => commands::run_render(&file, password, &pages, dpi, &out),
        Commands::Text {
            file,
            page,
            password,
        } => commands::run_text(&file, password, page),
        Commands::Search {
            file,
            query,
            match_case,
            limit,
            password,
            json,
        } => commands::run_search(&file, password, &query, match_case, limit, json),
        Commands::Toc {
            file,
            password,
            json,
        } => commands::run_toc(&file, password, json),
        Commands::Layers {
            file,
            password,
            json,
        } => commands::run_layers(&file, password.as_deref(), json),
        Commands::TableTsv {
            file,
            page,
            password,
        } => commands::run_table_tsv(&file, password, page),
        Commands::Merge {
            inputs,
            out,
            password,
        } => commands::run_merge(inputs, password.as_deref(), &out),
        Commands::Split {
            file,
            pages,
            out,
            password,
        } => commands::run_split(file, password, pages, &out),
        Commands::Print {
            file,
            list_printers,
            printer,
            pages,
            copies,
            grayscale,
            booklet,
            scale,
            n_up,
            duplex,
            password,
            dry_run,
        } => commands::run_print(
            file,
            password,
            list_printers,
            PrintOptions {
                printer_name: printer,
                page_ranges: pages,
                subset: PrintPageSubset::All,
                copies,
                auto_rotate: true,
                grayscale,
                scale: scale.into(),
                n_up: n_up.into(),
                booklet,
                duplex: duplex.into(),
            },
            dry_run,
        ),
        Commands::Bench {
            file,
            dpi,
            password,
            json,
        } => commands::run_bench(&file, password, dpi, json),
        other => dispatch_office(other),
    }
}

fn dispatch_office(cmd: Commands) -> zunpdf_core::ZunResult<()> {
    match cmd {
        Commands::Compress {
            file,
            preset,
            strip_metadata,
            out,
            password,
            json,
        } => {
            commands_office::run_compress(file, password, preset.into(), strip_metadata, &out, json)
        }
        Commands::Redact {
            file,
            rects,
            label,
            out,
            password,
            json,
        } => commands_office::run_redact(file, password, &rects, label.as_deref(), &out, json),
        Commands::Organize {
            file,
            spec,
            out,
            password,
        } => commands_office::run_organize(file, password, &spec, &out),
        Commands::ImagesToPdf { images, out } => commands_office::run_images_to_pdf(images, &out),
        other => dispatch_office_tools(other),
    }
}

fn dispatch_office_tools(cmd: Commands) -> zunpdf_core::ZunResult<()> {
    match cmd {
        Commands::Watermark {
            file,
            text,
            opacity,
            font_size,
            angle,
            pages,
            out,
            password,
        } => commands_office::run_watermark(
            file,
            password,
            WatermarkOptions {
                text,
                opacity,
                font_size,
                angle_deg: angle,
                color_rgb: [15, 110, 110],
                page_ranges: pages,
            },
            &out,
        ),
        Commands::PageNumbers {
            file,
            prefix,
            start,
            pad,
            position,
            pages,
            out,
            password,
        } => commands_office::run_page_numbers(
            file,
            password,
            PageNumberOptions {
                prefix,
                start_number: start,
                pad_digits: pad,
                position: position.into(),
                font_size: 10.5,
                page_ranges: pages,
            },
            &out,
        ),
        Commands::Stamp {
            file,
            image,
            page,
            rect,
            remove_white,
            opacity,
            out,
            password,
        } => {
            if page == 0 {
                return Err(ZunError::InvalidArgument("--page must be >= 1".to_string()));
            }
            let parsed_rect = commands_office::parse_rect_csv(&rect)?;
            commands_office::run_stamp(
                file,
                password,
                &image,
                StampPlacement {
                    page_index: page - 1,
                    rect: parsed_rect,
                    remove_white_bg: remove_white,
                    white_threshold: 235,
                    opacity,
                },
                &out,
            )
        }
        other => dispatch_office_security_compare(other),
    }
}

fn dispatch_office_security_compare(cmd: Commands) -> zunpdf_core::ZunResult<()> {
    match cmd {
        Commands::Protect {
            file,
            user_pw,
            owner_pw,
            no_print,
            no_copy,
            no_modify,
            out,
            password,
        } => commands_office::run_protect(
            &file,
            password.as_deref(),
            &ProtectOptions {
                user_password: user_pw,
                owner_password: owner_pw.unwrap_or_default(),
                allow_print: !no_print,
                allow_copy: !no_copy,
                allow_modify: !no_modify,
            },
            &out,
        ),
        Commands::Unlock {
            file,
            password,
            out,
        } => commands_office::run_unlock(&file, &password, &out),
        Commands::Compare {
            left,
            right,
            left_password,
            right_password,
            password,
            diff_dir,
            json,
        } => commands_office::run_compare(
            left,
            left_password.or_else(|| password.clone()),
            right,
            right_password.or(password),
            diff_dir,
            json,
        ),
        Commands::Annotate {
            file,
            kind,
            page,
            rect,
            text,
            author,
            color,
            out,
            password,
            json,
        } => commands_office::run_annotate(
            file,
            password,
            kind.into(),
            page,
            &rect,
            text,
            author,
            &color,
            &out,
            json,
        ),
        Commands::Forms { action } => match action {
            FormsSubcommand::List {
                file,
                password,
                json,
            } => commands_office::run_forms_list(file, password, json),
            FormsSubcommand::Fill {
                file,
                fields,
                flatten,
                out,
                password,
                json,
            } => commands_office::run_forms_fill(file, password, &fields, flatten, &out, json),
        },
        other => dispatch_phase3(other),
    }
}

#[allow(clippy::too_many_arguments)]
fn build_sign_request(
    pfx: Option<PathBuf>,
    password: String,
    windows_thumbprint: Option<String>,
    pkcs11_dll: Option<String>,
    slot_id: Option<u64>,
    cert_id: String,
    reason: String,
    location: String,
    tsa_url: Option<String>,
    visible_page: Option<u32>,
    visible_rect: Option<&str>,
) -> zunpdf_core::ZunResult<DigitalSignRequest> {
    let (source, cert_path_or_id) = if let Some(p) = pfx {
        (
            CertificateSourceKind::Pkcs12File,
            p.to_string_lossy().into_owned(),
        )
    } else if let Some(tp) = windows_thumbprint {
        (CertificateSourceKind::WindowsStore, tp)
    } else if pkcs11_dll.is_some() || !cert_id.trim().is_empty() {
        (CertificateSourceKind::Pkcs11Token, cert_id)
    } else {
        return Err(ZunError::InvalidArgument(
            "Supply --pfx, --windows-thumbprint, or --pkcs11-dll".to_string(),
        ));
    };
    let visible_page_index = match visible_page {
        Some(0) => {
            return Err(ZunError::InvalidArgument(
                "--visible-page must be >= 1".to_string(),
            ));
        }
        Some(p) => Some(p - 1),
        None => None,
    };
    let parsed_vis_rect = visible_rect
        .map(|r| {
            let pr = commands_office::parse_rect_csv(r)?;
            Ok::<[f32; 4], ZunError>([pr.left, pr.bottom, pr.right, pr.top])
        })
        .transpose()?;
    Ok(DigitalSignRequest {
        source,
        cert_path_or_id,
        pin_or_password: password,
        module_path: pkcs11_dll,
        slot_id,
        reason: (!reason.trim().is_empty()).then_some(reason),
        location: (!location.trim().is_empty()).then_some(location),
        tsa_url,
        visible_page_index,
        visible_rect: parsed_vis_rect,
        stamp_png_bytes: None,
    })
}

fn dispatch_phase3(cmd: Commands) -> zunpdf_core::ZunResult<()> {
    match cmd {
        Commands::VerifySig { file, json } => commands_phase3::run_verify_sig(&file, json),
        Commands::ListCerts { pkcs11_dll, json } => {
            commands_phase3::run_list_certs(pkcs11_dll.as_deref(), json)
        }
        Commands::Sign {
            file,
            out,
            pfx,
            password,
            windows_thumbprint,
            pkcs11_dll,
            slot_id,
            cert_id,
            reason,
            location,
            tsa_url,
            visible_page,
            visible_rect,
            json,
        } => {
            let req = build_sign_request(
                pfx,
                password,
                windows_thumbprint,
                pkcs11_dll,
                slot_id,
                cert_id,
                reason,
                location,
                tsa_url,
                visible_page,
                visible_rect.as_deref(),
            )?;
            commands_phase3::run_sign(&file, &out, &req, json)
        }
        Commands::DetectScanned {
            file,
            password,
            json,
        } => commands_phase3::run_detect_scanned(&file, password.as_deref(), json),
        Commands::Ocr {
            file,
            out,
            lang,
            pages,
            password,
            no_rotate,
            no_deskew,
            json,
        } => commands_phase3::run_ocr(
            &file,
            password.as_deref(),
            &OcrOptions {
                language: lang,
                auto_rotate: !no_rotate,
                deskew: !no_deskew,
                page_ranges: pages,
                render_dpi: 300.0,
            },
            &out,
            json,
        ),
        other => dispatch_phase3_tools(other),
    }
}

fn dispatch_phase3_tools(cmd: Commands) -> zunpdf_core::ZunResult<()> {
    match cmd {
        Commands::ExportDocx {
            file,
            out,
            password,
            json,
        } => commands_phase3::run_export_docx(&file, password.as_deref(), &out, json),
        Commands::ExportXlsx {
            file,
            out,
            password,
            json,
        } => commands_phase3::run_export_xlsx(file, password, &out, json),
        Commands::Addons {
            install,
            manifest_url,
            json,
        } => commands_phase3::run_addons(
            install.map(|a| match a {
                AddonArg::OcrVi => AddonId::OcrVietnamesePack,
            }),
            manifest_url.as_deref(),
            json,
        ),
        Commands::Ai {
            file,
            prompt,
            provider,
            model,
            base_url,
            api_key_env,
            openapi_spec,
            password,
            no_mask_pii,
            dry_run,
            json,
        } => commands_phase3::run_ai_prompt(
            &file,
            password.as_deref(),
            prompt,
            provider.into(),
            model,
            base_url,
            api_key_env.as_deref(),
            openapi_spec.as_deref(),
            !no_mask_pii,
            dry_run,
            json,
        ),
        _ => Ok(()),
    }
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match dispatch(cli) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("zunpdf error: {err}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_print_split_forms_annotate_and_sign_cli_arguments() {
        let parsed = Cli::try_parse_from([
            "zunpdf",
            "print",
            "doc.pdf",
            "--pages",
            "1-4",
            "--scale",
            "poster-a3",
            "--n-up",
            "2",
            "--duplex",
            "long-edge",
            "--grayscale",
            "--booklet",
            "--password",
            "sec",
            "--dry-run",
        ])
        .expect("parse print args");
        assert!(matches!(
            parsed.command,
            Commands::Print {
                grayscale: true,
                booklet: true,
                dry_run: true,
                duplex: crate::cli::DuplexArg::LongEdge,
                password: Some(_),
                ..
            }
        ));

        let split = Cli::try_parse_from([
            "zunpdf", "split", "in.pdf", "--pages", "1,3", "--out", "out.pdf",
        ])
        .expect("parse split args");
        assert!(matches!(split.command, Commands::Split { .. }));

        let ann = Cli::try_parse_from([
            "zunpdf",
            "annotate",
            "doc.pdf",
            "--kind",
            "highlight",
            "--page",
            "2",
            "--rect",
            "10,20,100,40",
            "--out",
            "out.pdf",
        ])
        .expect("parse annotate");
        assert!(matches!(ann.command, Commands::Annotate { page: 2, .. }));

        let frm = Cli::try_parse_from([
            "zunpdf",
            "forms",
            "fill",
            "form.pdf",
            "--set",
            "Name=An",
            "--flatten",
            "--out",
            "filled.pdf",
        ])
        .expect("parse forms fill");
        assert!(matches!(
            frm.command,
            Commands::Forms {
                action: FormsSubcommand::Fill { flatten: true, .. }
            }
        ));
    }

    #[test]
    fn parses_sign_verify_and_addons_cli_arguments() {
        let sign = Cli::try_parse_from([
            "zunpdf",
            "sign",
            "doc.pdf",
            "--out",
            "signed.pdf",
            "--pkcs11-dll",
            "C:\\Windows\\System32\\vnpt.dll",
            "--slot-id",
            "2",
            "--visible-page",
            "1",
            "--visible-rect",
            "40,40,220,90",
        ])
        .expect("parse sign");
        assert!(matches!(
            sign.command,
            Commands::Sign {
                slot_id: Some(2),
                visible_page: Some(1),
                ..
            }
        ));

        let verify = Cli::try_parse_from(["zunpdf", "verify-sig", "signed.pdf", "--json"])
            .expect("parse verify-sig");
        assert!(matches!(
            verify.command,
            Commands::VerifySig { json: true, .. }
        ));

        let addons = Cli::try_parse_from(["zunpdf", "addons", "--install", "ocr-vi", "--json"])
            .expect("parse addons");
        assert!(matches!(
            addons.command,
            Commands::Addons {
                install: Some(AddonArg::OcrVi),
                json: true,
                ..
            }
        ));
    }
}
