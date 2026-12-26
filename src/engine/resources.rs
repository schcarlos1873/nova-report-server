//! Materialização de recursos externos na execução (depois da checagem léxica de `policy`).
//!
//! - Fontes inline de arquivo: o caminho é resolvido, canonicalizado (segue links simbólicos) e
//!   conferido de novo contra as pastas permitidas; o `.nrep` passa ao engine o caminho absoluto.
//! - Imagens `file` e elementos com caminho literal: lidas aqui (limite de tamanho, tipo conferido
//!   pelos bytes) e passadas ao engine como `data:` URI. O engine não lê arquivos por conta própria.
//! - Imagens `url`: baixadas aqui com cliente próprio (host permitido também em cada redirecionamento,
//!   limite de tamanho, tempo limite) e passadas como `data:` URI. O download sem restrição do
//!   `nova-application` nunca é acionado.

use std::path::{Path, PathBuf};
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as B64;
use nova_domain::report::{ElementKind, ImageKind, ReportDefinition};

use super::policy::{INLINE_FILE_PROVIDERS, ResourcePolicy, literal_image_path};
use crate::error::AppError;

const MAX_REDIRECTS: usize = 5;
const FETCH_TIMEOUT: Duration = Duration::from_secs(20);

/// Cliente HTTP das imagens `url`, com a allowlist aplicada também aos redirecionamentos.
pub fn image_client(policy: &ResourcePolicy) -> reqwest::Client {
    let p = policy.clone();
    let redirect = reqwest::redirect::Policy::custom(move |attempt| {
        if attempt.previous().len() >= MAX_REDIRECTS {
            return attempt.error("redirecionamentos demais");
        }
        match p.check_image_url(attempt.url().as_str()) {
            Ok(_) => attempt.follow(),
            Err(m) => attempt.error(format!("redirecionamento recusado: {m}")),
        }
    });
    reqwest::Client::builder()
        .redirect(redirect)
        .timeout(FETCH_TIMEOUT)
        .connect_timeout(Duration::from_secs(5))
        .user_agent(concat!("NovaReportServer/", env!("CARGO_PKG_VERSION")))
        .build()
        .expect("cliente HTTP de imagens")
}

/// Marcador exibido no lugar de uma imagem indisponível: retângulo cinza claro, borda tracejada e
/// um "×" (sem texto, para não depender de fonte). SVG aceito pelo engine via `data:` URI.
const PLACEHOLDER_SVG: &str = concat!(
    r##"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="48" viewBox="0 0 64 48">"##,
    r##"<rect x="0.75" y="0.75" width="62.5" height="46.5" fill="#f1f3f5" stroke="#adb5bd" stroke-width="1.5" stroke-dasharray="4 3"/>"##,
    r##"<path d="M24 16L40 32M40 16L24 32" stroke="#868e96" stroke-width="2.5" stroke-linecap="round"/></svg>"##
);

fn placeholder_uri() -> String {
    data_uri("image/svg+xml", PLACEHOLDER_SVG.as_bytes())
}

/// Último componente de um caminho, aceitando `/` e `\` (o caminho vem do designer, possivelmente Windows).
fn base_name(raw: &str) -> &str {
    let t = raw.trim().trim_end_matches(['/', '\\']);
    t.rsplit(['/', '\\']).next().filter(|n| !n.is_empty()).unwrap_or(t)
}

/// Host de uma URL para mensagens (nunca a URL inteira: pode carregar tokens).
fn url_host(raw: &str) -> String {
    reqwest::Url::parse(raw.trim()).ok().and_then(|u| u.host_str().map(str::to_owned)).unwrap_or_else(|| "URL inválida".into())
}

fn image_warning(what: &str, reason: &str) -> String {
    format!(
        "{what} indisponível no servidor ({reason}); incorpore a imagem no designer (tipo Incorporada) antes de publicar"
    )
}

/// Motivo sem caminho completo: cita só o nome do arquivo.
fn file_reason(raw: &str, err: &str) -> String {
    let name = base_name(raw);
    let reason = err.replace(raw.trim(), name);
    if reason.contains(name) { reason } else { format!("{reason}: {name}") }
}

fn url_reason(raw: &str, err: &str) -> String {
    let host = url_host(raw);
    if err.contains(&host) { err.to_owned() } else { format!("{err}: {host}") }
}

async fn local_image_or_placeholder(raw: &str, what: &str, policy: &ResourcePolicy, warnings: &mut Vec<String>) -> (String, &'static str) {
    let result = match policy.check_local_path(raw) {
        Ok(()) => read_local_image(raw, policy).await,
        Err(e) => Err(e),
    };
    match result {
        Ok((bytes, mime)) => (data_uri(mime, &bytes), mime),
        Err(e) => {
            warnings.push(image_warning(what, &file_reason(raw, &e)));
            (placeholder_uri(), "image/svg+xml")
        }
    }
}

/// Imagens (`images[]` file/url e elementos com caminho literal): falha ao obtê-las NÃO derruba a
/// execução; vira o marcador SVG + um aviso (só nome do arquivo/host, nunca o caminho/URL).
async fn materialize_images(def: &mut ReportDefinition, policy: &ResourcePolicy, client: &reqwest::Client) -> Vec<String> {
    let mut warnings = Vec::new();
    for img in def.images.iter_mut() {
        let what = format!("imagem '{}'", img.name);
        let (value, mime) = match img.kind {
            ImageKind::File => local_image_or_placeholder(&img.value, &what, policy, &mut warnings).await,
            ImageKind::Url => match fetch_image(&img.value, policy, client).await {
                Ok((bytes, mime)) => (data_uri(mime, &bytes), mime),
                Err(e) => {
                    warnings.push(image_warning(&what, &url_reason(&img.value, &e)));
                    (placeholder_uri(), "image/svg+xml")
                }
            },
            ImageKind::Embedded | ImageKind::Database => continue,
        };
        img.value = value;
        img.mime_type = Some(mime.into());
        img.kind = ImageKind::Embedded;
    }
    for band in def.bands.iter_mut() {
        for el in band.elements.iter_mut() {
            let ElementKind::Image { source, .. } = &mut el.kind else { continue };
            let Some(raw) = literal_image_path(source).map(str::to_owned) else { continue };
            let what = format!("imagem do elemento '{}'", el.id);
            *source = local_image_or_placeholder(&raw, &what, policy, &mut warnings).await.0;
        }
    }
    warnings
}

/// Avisos de imagens que não poderão ser resolvidas no servidor (usado na publicação/análise).
/// Lê/baixa as imagens para confirmar; não altera o relatório.
pub async fn image_warnings(def: &ReportDefinition, policy: &ResourcePolicy, client: &reqwest::Client) -> Vec<String> {
    if policy.allow_unmanaged {
        return Vec::new();
    }
    let mut copy = def.clone();
    materialize_images(&mut copy, policy, client).await
}

/// Aplica a política na prática e devolve a definição pronta para o engine, mais os avisos de
/// imagens substituídas por marcador. Fontes de dados de arquivo fora da política/inexistentes
/// continuam sendo ERRO (dados são essenciais).
pub async fn materialize(
    mut def: ReportDefinition,
    policy: &ResourcePolicy,
    client: &reqwest::Client,
) -> Result<(ReportDefinition, Vec<String>), AppError> {
    if policy.allow_unmanaged {
        return Ok((def, Vec::new()));
    }
    let fail = |what: String, e: String| AppError::Render(format!("{what}: {e}"));

    for ds in def.data_sources.iter_mut() {
        if ds.connection_ref.is_some() || !INLINE_FILE_PROVIDERS.contains(&ds.provider) {
            continue;
        }
        let Some(raw) = ds.options.get("path").cloned() else { continue };
        let what = format!("fonte '{}'", ds.id);
        policy.check_local_path(&raw).map_err(|e| fail(what.clone(), e))?;
        let resolved = resolve_local(&raw, &policy.local_roots).await.map_err(|e| fail(what, e))?;
        ds.options.insert("path".into(), resolved.to_string_lossy().into_owned());
    }

    let warnings = materialize_images(&mut def, policy, client).await;
    for w in &warnings {
        tracing::warn!(aviso = %w, "imagem substituída por marcador");
    }
    Ok((def, warnings))
}

fn data_uri(mime: &str, bytes: &[u8]) -> String {
    format!("data:{mime};base64,{}", B64.encode(bytes))
}

/// Resolve um caminho (absoluto, ou relativo a cada pasta permitida, na ordem configurada) para um
/// arquivo existente cujo caminho canônico esteja dentro de uma pasta permitida.
pub async fn resolve_local(raw: &str, roots: &[PathBuf]) -> Result<PathBuf, String> {
    let (raw, roots) = (PathBuf::from(raw.trim()), roots.to_vec());
    // canonicalize pode bloquear (compartilhamento de rede lento): fora das threads do runtime.
    tokio::task::spawn_blocking(move || resolve_local_blocking(&raw, &roots))
        .await
        .map_err(|e| e.to_string())?
}

fn resolve_local_blocking(raw: &Path, roots: &[PathBuf]) -> Result<PathBuf, String> {
    let canonical_roots: Vec<PathBuf> = roots.iter().filter_map(|r| std::fs::canonicalize(r).ok()).collect();
    if canonical_roots.is_empty() {
        return Err("nenhuma pasta permitida está acessível no servidor".into());
    }
    let candidates: Vec<PathBuf> =
        if raw.is_absolute() { vec![raw.to_path_buf()] } else { roots.iter().map(|r| r.join(raw)).collect() };
    let mut escaped = false;
    for c in candidates {
        let Ok(real) = std::fs::canonicalize(&c) else { continue };
        if !canonical_roots.iter().any(|r| real.starts_with(r)) {
            escaped = true; // link simbólico (ou junção) apontando para fora das pastas permitidas
            continue;
        }
        if real.is_file() {
            return Ok(real);
        }
    }
    Err(if escaped {
        "o caminho aponta para fora das pastas permitidas".into()
    } else {
        format!("arquivo não encontrado: {}", raw.display())
    })
}

/// Resolve o caminho absoluto de uma fonte cadastrada para um arquivo existente (segue links).
/// Sem allowlist de pastas: o caminho foi cadastrado por quem administra as fontes.
pub async fn resolve_managed_file(raw: &str) -> Result<PathBuf, String> {
    let raw = PathBuf::from(raw.trim());
    tokio::task::spawn_blocking(move || {
        let real = std::fs::canonicalize(&raw).map_err(|_| format!("arquivo não encontrado: {}", raw.display()))?;
        if real.is_file() { Ok(real) } else { Err(format!("o caminho não é um arquivo: {}", raw.display())) }
    })
    .await
    .map_err(|e| e.to_string())?
}

async fn read_local_image(raw: &str, policy: &ResourcePolicy) -> Result<(Vec<u8>, &'static str), String> {
    let path = resolve_local(raw, &policy.local_roots).await?;
    let len = tokio::fs::metadata(&path).await.map_err(|e| e.to_string())?.len();
    if len > policy.image_max_bytes {
        return Err(format!("imagem com {len} bytes excede o limite de {} bytes", policy.image_max_bytes));
    }
    let bytes = tokio::fs::read(&path).await.map_err(|e| e.to_string())?;
    let mime = sniff_image(&bytes).ok_or("o arquivo não é uma imagem reconhecida (png, jpg, gif, webp, bmp ou svg)")?;
    Ok((bytes, mime))
}

async fn fetch_image(
    raw: &str,
    policy: &ResourcePolicy,
    client: &reqwest::Client,
) -> Result<(Vec<u8>, &'static str), String> {
    let url = policy.check_image_url(raw)?;
    let host = url.host_str().unwrap_or("").to_string();
    // Mensagens citam só o host: a URL pode carregar tokens na query string.
    let mut res = client
        .get(url)
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .map_err(|e| format!("falha ao baixar de {host}: {}", e.without_url()))?;
    let max = policy.image_max_bytes;
    if res.content_length().is_some_and(|n| n > max) {
        return Err(format!("imagem excede o limite de {max} bytes"));
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = res.chunk().await.map_err(|e| format!("falha ao baixar de {host}: {}", e.without_url()))? {
        if (bytes.len() + chunk.len()) as u64 > max {
            return Err(format!("imagem excede o limite de {max} bytes"));
        }
        bytes.extend_from_slice(&chunk);
    }
    let mime = sniff_image(&bytes).ok_or_else(|| format!("o conteúdo baixado de {host} não é uma imagem reconhecida"))?;
    Ok((bytes, mime))
}

/// Tipo da imagem pelos bytes (não confia em extensão nem em Content-Type).
pub fn sniff_image(b: &[u8]) -> Option<&'static str> {
    if b.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if b.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("image/jpeg")
    } else if b.starts_with(b"GIF87a") || b.starts_with(b"GIF89a") {
        Some("image/gif")
    } else if b.len() >= 12 && &b[0..4] == b"RIFF" && &b[8..12] == b"WEBP" {
        Some("image/webp")
    } else if b.starts_with(b"BM") && b.len() > 26 {
        Some("image/bmp")
    } else {
        let head = String::from_utf8_lossy(&b[..b.len().min(1024)]).to_ascii_lowercase();
        let head = head.trim_start_matches('\u{feff}').trim_start();
        (head.starts_with("<svg") || ((head.starts_with("<?xml") || head.starts_with("<!--")) && head.contains("<svg")))
            .then_some("image/svg+xml")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR";

    struct TempDir(PathBuf);
    impl TempDir {
        fn new() -> Self {
            let d = std::env::temp_dir().join(format!("nova-res-test-{}", uuid::Uuid::new_v4()));
            std::fs::create_dir_all(&d).unwrap();
            Self(std::fs::canonicalize(d).unwrap())
        }
    }
    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn policy(root: &Path) -> ResourcePolicy {
        ResourcePolicy { local_roots: vec![root.to_path_buf()], image_max_bytes: 1024, ..Default::default() }
    }

    fn def(v: serde_json::Value) -> ReportDefinition {
        let mut base = serde_json::json!({
            "$schema": "https://novareport.dev/schema/nrep-1.json",
            "schemaVersion": "1.0",
            "meta": { "title": "t" },
            "dataSources": [], "images": [], "bands": []
        });
        for (k, val) in v.as_object().unwrap() {
            base[k] = val.clone();
        }
        ReportDefinition::from_json(&base.to_string()).unwrap()
    }

    #[test]
    fn sniffs_common_formats_and_rejects_text() {
        assert_eq!(sniff_image(PNG), Some("image/png"));
        assert_eq!(sniff_image(b"<?xml version=\"1.0\"?><svg></svg>"), Some("image/svg+xml"));
        assert_eq!(sniff_image(b"root:x:0:0:root:/root:/bin/bash"), None);
    }

    #[tokio::test]
    async fn file_image_and_inline_sqlite_are_materialized() {
        let root = TempDir::new();
        std::fs::create_dir_all(root.0.join("marcas")).unwrap();
        std::fs::write(root.0.join("marcas/logo.png"), PNG).unwrap();
        std::fs::write(root.0.join("vendas.db"), b"").unwrap();
        let d = def(serde_json::json!({
            "dataSources": [{ "id": "a", "provider": "sqlite", "options": { "path": "vendas.db" } }],
            "images": [{ "name": "logo", "kind": "file", "value": "marcas/logo.png" }],
            "bands": [{ "id": "h", "type": "pageHeader", "height": 10, "elements": [
                { "id": "e", "type": "image", "source": "marcas/logo.png", "x": 0, "y": 0, "width": 1, "height": 1 }
            ]}]
        }));
        let p = policy(&root.0);
        let (out, warns) = materialize(d, &p, &image_client(&p)).await.expect("materializa");
        assert!(warns.is_empty(), "{warns:?}");
        assert_eq!(out.data_sources[0].options["path"], root.0.join("vendas.db").to_string_lossy());
        assert_eq!(out.images[0].kind, ImageKind::Embedded);
        assert!(out.images[0].value.starts_with("data:image/png;base64,"));
        let ElementKind::Image { source, .. } = &out.bands[0].elements[0].kind else { panic!() };
        assert!(source.starts_with("data:image/png;base64,"));
    }

    #[tokio::test]
    async fn missing_non_image_and_oversized_files_become_placeholder_with_warning() {
        let root = TempDir::new();
        std::fs::write(root.0.join("texto.png"), b"nao sou imagem").unwrap();
        let mut big = PNG.to_vec();
        big.resize(2048, 0);
        std::fs::write(root.0.join("grande.png"), &big).unwrap();
        let p = policy(&root.0);
        for name in ["nao-existe.png", "texto.png", "grande.png"] {
            let d = def(serde_json::json!({ "images": [{ "name": "x", "kind": "file", "value": name }] }));
            let (out, warns) = materialize(d, &p, &image_client(&p)).await.expect(name);
            assert_eq!(out.images[0].kind, ImageKind::Embedded, "{name}");
            assert!(out.images[0].value.starts_with("data:image/svg+xml;base64,"), "{name}");
            assert_eq!(warns.len(), 1, "{name}");
            assert!(warns[0].contains("imagem 'x' indisponível no servidor") && warns[0].contains(name), "{}", warns[0]);
            assert!(warns[0].contains("Incorporada"), "{}", warns[0]);
        }
    }

    #[tokio::test]
    async fn missing_element_image_with_windows_path_cites_only_file_name() {
        let root = TempDir::new();
        let p = policy(&root.0);
        let d = def(serde_json::json!({ "bands": [{ "id": "h", "type": "pageHeader", "height": 10, "elements": [
            { "id": "img_1", "type": "image", "source": r"C:\Projetos\Schnaider\nova-report\examples\pslogo.jpg", "x": 0, "y": 0, "width": 1, "height": 1 }
        ]}]}));
        let (out, warns) = materialize(d, &p, &image_client(&p)).await.expect("não falha");
        let ElementKind::Image { source, .. } = &out.bands[0].elements[0].kind else { panic!() };
        assert!(source.starts_with("data:image/svg+xml;base64,"));
        assert_eq!(warns.len(), 1);
        assert!(warns[0].starts_with("imagem do elemento 'img_1' indisponível no servidor ("), "{}", warns[0]);
        assert!(warns[0].contains("pslogo.jpg") && !warns[0].contains("Schnaider"), "{}", warns[0]);
    }

    #[tokio::test]
    async fn path_outside_policy_becomes_placeholder_without_touching_disk() {
        let root = TempDir::new();
        let outside = TempDir::new();
        std::fs::write(outside.0.join("segredo.png"), PNG).unwrap(); // existe, mas está fora das pastas
        let p = policy(&root.0);
        let path = outside.0.join("segredo.png").to_string_lossy().into_owned();
        let d = def(serde_json::json!({ "images": [{ "name": "x", "kind": "file", "value": path }] }));
        let (out, warns) = materialize(d, &p, &image_client(&p)).await.expect("não falha");
        assert!(out.images[0].value.starts_with("data:image/svg+xml;base64,"));
        assert!(warns[0].contains("fora das pastas permitidas") && warns[0].contains("segredo.png"), "{}", warns[0]);
        assert!(!warns[0].contains(&outside.0.to_string_lossy().into_owned()), "{}", warns[0]);
    }

    #[tokio::test]
    async fn missing_csv_data_source_is_still_an_error() {
        let root = TempDir::new();
        let p = policy(&root.0);
        let d = def(serde_json::json!({ "dataSources": [{ "id": "c", "provider": "csv", "options": { "path": "nao-existe.csv" } }] }));
        let err = materialize(d, &p, &image_client(&p)).await.expect_err("dados são essenciais");
        assert!(matches!(err, AppError::Render(_)), "{err:?}");
    }

    #[tokio::test]
    async fn image_warnings_does_not_modify_definition() {
        let root = TempDir::new();
        let p = policy(&root.0);
        let d = def(serde_json::json!({ "images": [{ "name": "x", "kind": "file", "value": "nao-existe.png" }] }));
        let w = image_warnings(&d, &p, &image_client(&p)).await;
        assert_eq!(w.len(), 1);
        assert_eq!(d.images[0].kind, ImageKind::File);
    }

    #[test]
    fn placeholder_is_recognized_as_svg() {
        assert_eq!(sniff_image(PLACEHOLDER_SVG.as_bytes()), Some("image/svg+xml"));
    }

    /// Servidor HTTP mínimo: responde sempre `response` (uma conexão por requisição).
    async fn serve(response: Vec<u8>) -> u16 {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            while let Ok((mut s, _)) = listener.accept().await {
                let mut buf = [0u8; 2048];
                let _ = s.read(&mut buf).await;
                let _ = s.write_all(&response).await;
            }
        });
        port
    }

    fn url_policy() -> ResourcePolicy {
        ResourcePolicy { image_hosts: vec!["127.0.0.1".into()], image_allow_http: true, image_max_bytes: 1024, ..Default::default() }
    }

    #[tokio::test]
    async fn url_image_is_downloaded_and_embedded() {
        let mut resp = format!("HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", PNG.len()).into_bytes();
        resp.extend_from_slice(PNG);
        let port = serve(resp).await;
        let p = url_policy();
        let d = def(serde_json::json!({ "images": [{ "name": "x", "kind": "url", "value": format!("http://127.0.0.1:{port}/logo.png") }] }));
        let (out, _) = materialize(d, &p, &image_client(&p)).await.expect("baixa");
        assert_eq!(out.images[0].kind, ImageKind::Embedded);
        assert!(out.images[0].value.starts_with("data:image/png;base64,"));
    }

    #[tokio::test]
    async fn url_redirect_to_unlisted_host_and_non_image_become_placeholder_citing_host_only() {
        let p = url_policy();
        let redirect = b"HTTP/1.1 302 Found\r\nLocation: http://169.254.169.254/latest\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_vec();
        let html = b"HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nContent-Length: 6\r\nConnection: close\r\n\r\n<html>".to_vec();
        for resp in [redirect, html] {
            let port = serve(resp).await;
            let d = def(serde_json::json!({ "images": [{ "name": "x", "kind": "url", "value": format!("http://127.0.0.1:{port}/a.png?token=segredo") }] }));
            let (out, warns) = materialize(d, &p, &image_client(&p)).await.expect("não falha");
            assert!(out.images[0].value.starts_with("data:image/svg+xml;base64,"));
            assert_eq!(warns.len(), 1);
            assert!(warns[0].contains("127.0.0.1") && !warns[0].contains("segredo"), "{}", warns[0]);
        }
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn symlink_escaping_roots_is_rejected() {
        let root = TempDir::new();
        let outside = TempDir::new();
        std::fs::write(outside.0.join("segredo.db"), b"").unwrap();
        std::os::unix::fs::symlink(outside.0.join("segredo.db"), root.0.join("atalho.db")).unwrap();
        let err = resolve_local("atalho.db", std::slice::from_ref(&root.0)).await.expect_err("deve recusar");
        assert!(err.contains("fora das pastas"), "{err}");
    }
}
