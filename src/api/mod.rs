//! API REST v1. Contrato documentado em `docs/API.md`.
//! Opcionalmente serve a aplicação web (SPA) na mesma origem: ver [`router_with`].

mod api_tokens;
mod auth;
mod data_sources;
mod executions;
mod folders;
mod report_data_sources;
mod reports;
pub mod report_sources;
mod subscriptions;
mod users;

use std::path::PathBuf;
use std::sync::Arc;

use axum::body::Body;
use axum::extract::{DefaultBodyLimit, OriginalUri, Request, State};
use axum::http::header::{
    ALLOW, CACHE_CONTROL, CONTENT_SECURITY_POLICY, REFERRER_POLICY, X_CONTENT_TYPE_OPTIONS, X_FRAME_OPTIONS,
};
use axum::http::{HeaderValue, Method, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde_json::json;
use tower_http::services::{ServeDir, ServeFile};
use tower_http::set_header::SetResponseHeaderLayer;
use tower_http::trace::TraceLayer;

use crate::error::AppError;
use crate::state::AppState;

/// CSP única para API e UI. `frame-src blob:` permite o preview de PDF em `<iframe src="blob:...">`.
const CSP: &str = "default-src 'self'; script-src 'self'; style-src 'self'; img-src 'self' data: blob:; \
font-src 'self'; connect-src 'self'; frame-src blob:; object-src 'none'; base-uri 'none'; \
form-action 'self'; frame-ancestors 'none'";
const CACHE_IMMUTABLE: &str = "public, max-age=31536000, immutable";
const CACHE_REVALIDATE: &str = "no-cache";
/// Padrão das respostas da API (dados de relatório/pessoais); handlers podem definir outro.
const CACHE_NO_STORE: &str = "no-store";

/// CORS só para `/api/v1` e só para as origens de `NOVA_CORS_ORIGINS` (componente embutido em outro sistema).
/// Sem credenciais (cookies): o token vai no header `Authorization`. Expõe os headers que a exportação usa.
fn cors(origins: &[String]) -> Option<tower_http::cors::CorsLayer> {
    use axum::http::{HeaderName, header};
    use tower_http::cors::{AllowOrigin, CorsLayer};
    if origins.is_empty() {
        return None;
    }
    let list: Vec<HeaderValue> = origins.iter().filter_map(|o| HeaderValue::from_str(o).ok()).collect();
    Some(
        CorsLayer::new()
            .allow_origin(AllowOrigin::list(list))
            .allow_methods([Method::GET, Method::POST])
            .allow_headers([header::AUTHORIZATION, header::CONTENT_TYPE, header::ACCEPT, header::ACCEPT_LANGUAGE])
            .expose_headers([header::CONTENT_DISPOSITION, HeaderName::from_static("x-execution-id")])
            .max_age(std::time::Duration::from_secs(3600)),
    )
}

/// Ponto de entrada usado pelo `main.rs`: UI conforme `config.web_dir` (já validado no start).
pub fn router(state: AppState) -> Router {
    let web_dir = state.config.web_dir.clone();
    router_with(state, web_dir)
}

/// Monta o router com a aplicação web estática opcional em `web_dir` (`index.html` + `assets/`).
pub fn router_with(state: AppState, web_dir: Option<PathBuf>) -> Router {
    let ui = web_dir.map(|dir| Arc::new(WebUi::new(dir)));

    let v1 = Router::new()
        .route("/auth/login", post(auth::login))
        .route("/auth/me", get(auth::me))
        .route("/users", get(users::list).post(users::create))
        .route("/users/{id}", get(users::get).patch(users::update).delete(users::delete))
        .route("/roles", get(users::roles))
        .route("/api-tokens", get(api_tokens::list).post(api_tokens::create))
        .route("/api-tokens/{id}", axum::routing::delete(api_tokens::revoke))
        .route("/catalog", get(reports::catalog))
        .route("/reports", get(reports::list).post(reports::create))
        .route("/reports/analyze", post(reports::analyze))
        .route("/reports/move", post(folders::move_reports))
        .route("/folders", get(folders::list).post(folders::create).delete(folders::delete))
        .route("/reports/{id}", get(reports::get).patch(reports::update).delete(reports::delete))
        .route("/reports/{id}/content", get(reports::content))
        .route("/reports/{id}/parameters", get(reports::parameters))
        .route("/reports/{id}/versions", get(reports::versions))
        .route("/reports/{id}/versions/{version}/content", get(reports::version_content))
        .route("/reports/{id}/render", post(reports::render))
        .route("/reports/{id}/preview", post(reports::preview_report))
        .route("/reports/{id}/parameters/{name}/values", post(reports::parameter_values_list))
        .route(
            "/reports/{id}/data-sources",
            get(report_data_sources::get).put(report_data_sources::put),
        )
        .route("/reports/{id}/data-sources/{alias}/test", post(report_data_sources::test_alias))
        .route("/data-sources", get(data_sources::list).post(data_sources::create))
        .route("/data-sources/test", post(data_sources::test_draft))
        .route("/data-sources/{id}/test", post(data_sources::test_saved))
        .route(
            "/data-sources/{id}",
            get(data_sources::get).patch(data_sources::update).delete(data_sources::delete),
        )
        .route("/subscriptions", get(subscriptions::list).post(subscriptions::create))
        .route(
            "/subscriptions/{id}",
            get(subscriptions::get).put(subscriptions::replace).delete(subscriptions::delete),
        )
        .route("/executions", get(executions::list));
    let v1 = match cors(&state.config.cors_origins) {
        Some(layer) => v1.layer(layer),
        None => v1,
    };

    Router::new()
        .route("/health/live", get(|| async { StatusCode::OK }))
        .route("/health/ready", get(ready))
        .nest("/api/v1", v1)
        // Fallback único (o v1 aninhado não tem fallback próprio, então herda este):
        // decide entre 404 JSON (API/health) e a aplicação web.
        .fallback(move |req: Request| {
            let ui = ui.clone();
            async move { fallback(ui, req).await }
        })
        .layer(DefaultBodyLimit::max(state.config.max_body_bytes))
        .layer(TraceLayer::new_for_http())
        // Cabeçalhos em TODAS as respostas (API, estáticos, 404/405). `if_not_present`: o que o
        // handler definir prevalece (ex.: Cache-Control da UI).
        .layer(SetResponseHeaderLayer::if_not_present(CACHE_CONTROL, HeaderValue::from_static(CACHE_NO_STORE)))
        .layer(SetResponseHeaderLayer::if_not_present(X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff")))
        .layer(SetResponseHeaderLayer::if_not_present(REFERRER_POLICY, HeaderValue::from_static("no-referrer")))
        .layer(SetResponseHeaderLayer::if_not_present(X_FRAME_OPTIONS, HeaderValue::from_static("DENY")))
        .layer(SetResponseHeaderLayer::if_not_present(CONTENT_SECURITY_POLICY, HeaderValue::from_static(CSP)))
        .with_state(state)
}

/// Build estático da SPA. `spa` devolve `index.html` para caminhos inexistentes (deep links);
/// `assets` não tem fallback: asset ausente é 404 (nunca HTML com cache imutável).
struct WebUi {
    spa: ServeDir<ServeFile>,
    assets: ServeDir,
}

impl WebUi {
    fn new(dir: PathBuf) -> Self {
        let index = ServeFile::new(dir.join("index.html"));
        Self { spa: ServeDir::new(&dir).fallback(index), assets: ServeDir::new(&dir) }
    }
}

/// Prefixos reservados ao backend: nunca caem no `index.html`.
fn is_backend_path(path: &str) -> bool {
    ["/api", "/health"].iter().any(|p| path == *p || path.starts_with(&format!("{p}/")))
}

/// Segmento oculto (`.env`, `.git/...`), inclusive codificado (`%2e`).
fn has_hidden_segment(path: &str) -> bool {
    path.split('/').any(|s| s.starts_with('.') || s.get(..3).is_some_and(|p| p.eq_ignore_ascii_case("%2e")))
}

async fn fallback(ui: Option<Arc<WebUi>>, req: Request) -> Response {
    // Caminho original (independe de qualquer remoção de prefixo por `nest`).
    let path = req
        .extensions()
        .get::<OriginalUri>()
        .map(|u| u.0.path().to_owned())
        .unwrap_or_else(|| req.uri().path().to_owned());

    if is_backend_path(&path) {
        return AppError::NotFound("rota").into_response();
    }
    let Some(ui) = ui else {
        // Sem UI configurada: comportamento anterior (404 sem corpo).
        return StatusCode::NOT_FOUND.into_response();
    };
    if !matches!(*req.method(), Method::GET | Method::HEAD) {
        return (StatusCode::METHOD_NOT_ALLOWED, [(ALLOW, HeaderValue::from_static("GET, HEAD"))]).into_response();
    }
    if has_hidden_segment(&path) {
        return StatusCode::NOT_FOUND.into_response();
    }

    let is_asset = path.starts_with("/assets/");
    let served = if is_asset {
        ui.assets.clone().try_call(req).await.map(|r| r.map(Body::new))
    } else {
        ui.spa.clone().try_call(req).await.map(|r| r.map(Body::new))
    };
    let mut res = match served {
        Ok(r) => r,
        Err(e) => {
            tracing::error!(error = %e, %path, "falha ao servir arquivo da aplicação web");
            return StatusCode::INTERNAL_SERVER_ERROR.into_response();
        }
    };
    let ok = res.status().is_success() || res.status() == StatusCode::NOT_MODIFIED;
    let cache = if is_asset && ok { CACHE_IMMUTABLE } else { CACHE_REVALIDATE };
    res.headers_mut().insert(CACHE_CONTROL, HeaderValue::from_static(cache));
    res
}

/// Prontidão: banco acessível (para balanceador/orquestrador).
async fn ready(State(state): State<AppState>) -> impl IntoResponse {
    match sqlx::query("SELECT 1").execute(&state.pool).await {
        Ok(_) => (StatusCode::OK, Json(json!({ "status": "ok" }))),
        Err(e) => {
            tracing::warn!(error = %e, "readiness: banco indisponível");
            (StatusCode::SERVICE_UNAVAILABLE, Json(json!({ "status": "database_unavailable" })))
        }
    }
}

/// Normaliza caminho de pasta do catálogo: `/Vendas/Mensal` (sem barra final, sem `..`).
pub(crate) fn normalize_folder(raw: &str) -> Result<String, crate::error::AppError> {
    let parts: Vec<&str> = raw.split('/').map(str::trim).filter(|p| !p.is_empty()).collect();
    if parts.iter().any(|p| *p == "." || *p == ".." || p.chars().any(char::is_control)) || raw.len() > 400 {
        return Err(crate::error::AppError::BadRequest(format!("pasta inválida: {raw}")));
    }
    Ok(format!("/{}", parts.join("/")))
}

pub(crate) fn require_name(name: &str, field: &str) -> Result<String, crate::error::AppError> {
    let n = name.trim();
    if n.is_empty() || n.len() > 200 || n.contains('/') || n.chars().any(char::is_control) {
        return Err(crate::error::AppError::BadRequest(format!("{field} inválido (1-200 caracteres, sem '/')")));
    }
    Ok(n.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders() {
        assert_eq!(normalize_folder("").unwrap(), "/");
        assert_eq!(normalize_folder("/").unwrap(), "/");
        assert_eq!(normalize_folder("Vendas//Mensal/").unwrap(), "/Vendas/Mensal");
        assert!(normalize_folder("/a/../b").is_err());
    }

    #[test]
    fn backend_and_hidden_paths() {
        assert!(is_backend_path("/api"));
        assert!(is_backend_path("/api/v2/x"));
        assert!(is_backend_path("/health/x"));
        assert!(!is_backend_path("/apix"));
        assert!(!is_backend_path("/catalog/Vendas"));
        assert!(has_hidden_segment("/.env"));
        assert!(has_hidden_segment("/a/%2Egit/config"));
        assert!(!has_hidden_segment("/assets/app-abc.js"));
    }

    mod http {
        use std::path::{Path, PathBuf};
        use std::time::Duration;

        use axum::body::Body;
        use axum::http::{Request, StatusCode, header};
        use http_body_util::BodyExt;
        use sqlx::postgres::PgPoolOptions;
        use tower::ServiceExt;

        use crate::config::Config;
        use crate::engine::{ExecutorOptions, ReportExecutor};
        use crate::state::AppState;

        /// Estado com pool preguiçoso (não conecta enquanto não houver consulta).
        fn test_state() -> AppState {
            let config = Config {
                bind_addr: ([127, 0, 0, 1], 0).into(),
                database_url: "postgres://teste:teste@127.0.0.1:1/teste".into(),
                db_max_connections: 1,
                jwt_secret: vec![7u8; 32],
                jwt_ttl: Duration::from_secs(60),
                master_key: [9u8; 32],
                bootstrap_admin: None,
                max_concurrent_renders: 1,
                render_timeout: Duration::from_secs(5),
                max_body_bytes: 1024 * 1024,
                log_parameters: false,
                resources: Default::default(),
                scheduler_enabled: false,
                scheduler_interval: Duration::from_secs(30),
                delivery_dir: None,
                smtp: None,
                extensions_dirs: Vec::new(),
                system_fonts: false,
                fonts_dirs: Vec::new(),
                cors_origins: vec!["http://localhost:4200".into()],
                web_dir: None,
            };
            let pool = PgPoolOptions::new().connect_lazy(&config.database_url).expect("pool lazy");
            let executor = std::sync::Arc::new(ReportExecutor::new(ExecutorOptions {
                max_concurrent: 1,
                timeout: Duration::from_secs(5),
                extensions_dirs: Vec::new(),
                system_fonts: false,
                fonts_dirs: Vec::new(),
                resources: Default::default(),
            }));
            AppState::new(config, pool, executor)
        }

        struct TempWeb(PathBuf);
        impl TempWeb {
            fn new() -> Self {
                let dir = std::env::temp_dir().join(format!("nova-web-test-{}", uuid::Uuid::new_v4()));
                std::fs::create_dir_all(dir.join("assets")).unwrap();
                std::fs::write(dir.join("index.html"), "<!doctype html><title>NovaReport</title>").unwrap();
                std::fs::write(dir.join("assets/app-abc.js"), "console.log(1)").unwrap();
                std::fs::write(dir.join(".env"), "SEGREDO=1").unwrap();
                Self(dir)
            }
            fn path(&self) -> &Path {
                &self.0
            }
        }
        impl Drop for TempWeb {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }

        async fn call(app: axum::Router, method: &str, uri: &str) -> (StatusCode, header::HeaderMap, Vec<u8>) {
            let req = Request::builder().method(method).uri(uri).body(Body::empty()).unwrap();
            let res = app.oneshot(req).await.unwrap();
            let (parts, body) = res.into_parts();
            (parts.status, parts.headers, body.collect().await.unwrap().to_bytes().to_vec())
        }

        fn app_with_ui(web: &TempWeb) -> axum::Router {
            super::super::router_with(test_state(), Some(web.path().to_path_buf()))
        }

        fn assert_json_404(status: StatusCode, body: &[u8]) {
            assert_eq!(status, StatusCode::NOT_FOUND);
            let v: serde_json::Value = serde_json::from_slice(body).expect("corpo JSON");
            assert_eq!(v["error"], "not_found");
            assert!(v["message"].is_string());
        }

        #[tokio::test]
        async fn deep_link_serves_index_no_cache() {
            let web = TempWeb::new();
            let (s, h, b) = call(app_with_ui(&web), "GET", "/catalog/Vendas").await;
            assert_eq!(s, StatusCode::OK);
            assert_eq!(h[header::CACHE_CONTROL], "no-cache");
            assert!(h[header::CONTENT_TYPE].to_str().unwrap().starts_with("text/html"));
            assert!(String::from_utf8_lossy(&b).contains("NovaReport"));

            let (s, h, _) = call(app_with_ui(&web), "GET", "/").await;
            assert_eq!(s, StatusCode::OK);
            assert_eq!(h[header::CACHE_CONTROL], "no-cache");
            assert_eq!(h[header::CONTENT_SECURITY_POLICY], super::super::CSP);
        }

        #[tokio::test]
        async fn head_on_ui_has_no_body() {
            let web = TempWeb::new();
            let (s, h, b) = call(app_with_ui(&web), "HEAD", "/catalog/Vendas").await;
            assert_eq!(s, StatusCode::OK);
            assert_eq!(h[header::CACHE_CONTROL], "no-cache");
            assert!(b.is_empty());
        }

        #[tokio::test]
        async fn asset_is_immutable_and_missing_asset_is_404() {
            let web = TempWeb::new();
            let (s, h, b) = call(app_with_ui(&web), "GET", "/assets/app-abc.js").await;
            assert_eq!(s, StatusCode::OK);
            assert_eq!(h[header::CACHE_CONTROL], "public, max-age=31536000, immutable");
            assert_eq!(b, b"console.log(1)");

            let (s, h, _) = call(app_with_ui(&web), "GET", "/assets/nao-existe.js").await;
            assert_eq!(s, StatusCode::NOT_FOUND);
            assert_eq!(h[header::CACHE_CONTROL], "no-cache");
        }

        #[tokio::test]
        async fn unknown_backend_routes_are_json_404_even_with_ui() {
            let web = TempWeb::new();
            for uri in ["/api/v1/nao-existe", "/api/v2/x", "/api", "/api/", "/health/x", "/health"] {
                let (s, h, b) = call(app_with_ui(&web), "GET", uri).await;
                assert_json_404(s, &b);
                assert_eq!(h[header::CACHE_CONTROL], "no-store", "{uri}");
            }
            let (s, _, b) = call(app_with_ui(&web), "POST", "/api/v1/nao-existe").await;
            assert_json_404(s, &b);
        }

        #[tokio::test]
        async fn non_get_on_ui_is_405() {
            let web = TempWeb::new();
            let (s, h, b) = call(app_with_ui(&web), "POST", "/catalog/Vendas").await;
            assert_eq!(s, StatusCode::METHOD_NOT_ALLOWED);
            assert_eq!(h[header::ALLOW], "GET, HEAD");
            assert!(b.is_empty());
        }

        #[tokio::test]
        async fn hidden_files_and_traversal_are_not_served() {
            let web = TempWeb::new();
            for uri in ["/.env", "/%2eenv", "/assets/../.env", "/%2e%2e/%2e%2e/etc/passwd"] {
                let (s, _, b) = call(app_with_ui(&web), "GET", uri).await;
                assert!(!String::from_utf8_lossy(&b).contains("SEGREDO"), "{uri}");
                assert!(!String::from_utf8_lossy(&b).contains("root:"), "{uri}");
                let _ = s;
            }
            let (s, _, _) = call(app_with_ui(&web), "GET", "/.env").await;
            assert_eq!(s, StatusCode::NOT_FOUND);
        }

        async fn call_with(app: axum::Router, req: Request<Body>) -> (StatusCode, header::HeaderMap) {
            let res = app.oneshot(req).await.unwrap();
            (res.status(), res.headers().clone())
        }

        #[tokio::test]
        async fn cors_only_for_listed_origins() {
            let preflight = |origin: &str| {
                Request::builder()
                    .method("OPTIONS")
                    .uri("/api/v1/reports/00000000-0000-0000-0000-000000000001/preview")
                    .header("origin", origin)
                    .header("access-control-request-method", "POST")
                    .header("access-control-request-headers", "authorization,content-type")
                    .body(Body::empty())
                    .unwrap()
            };
            let app = super::super::router_with(test_state(), None);
            let (status, h) = call_with(app.clone(), preflight("http://localhost:4200")).await;
            assert_eq!(status, StatusCode::OK);
            assert_eq!(h.get("access-control-allow-origin").unwrap(), "http://localhost:4200");
            let allowed = h.get("access-control-allow-headers").unwrap().to_str().unwrap().to_ascii_lowercase();
            assert!(allowed.contains("authorization") && allowed.contains("content-type"), "{allowed}");
            assert!(h.get("access-control-allow-credentials").is_none());

            let (_, h) = call_with(app.clone(), preflight("https://intruso.example")).await;
            assert!(h.get("access-control-allow-origin").is_none());

            // resposta real (401 sem token) também leva os headers, para o navegador ler o erro
            let req = Request::builder()
                .method("GET")
                .uri("/api/v1/auth/me")
                .header("origin", "http://localhost:4200")
                .body(Body::empty())
                .unwrap();
            let (status, h) = call_with(app, req).await;
            assert_eq!(status, StatusCode::UNAUTHORIZED);
            assert_eq!(h.get("access-control-allow-origin").unwrap(), "http://localhost:4200");
            let exposed = h.get("access-control-expose-headers").unwrap().to_str().unwrap().to_ascii_lowercase();
            assert!(exposed.contains("content-disposition") && exposed.contains("x-execution-id"), "{exposed}");
        }

        #[tokio::test]
        async fn security_headers_on_api_response() {
            let app = super::super::router_with(test_state(), None);
            let (s, h, _) = call(app, "GET", "/health/live").await;
            assert_eq!(s, StatusCode::OK);
            assert_eq!(h[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
            assert_eq!(h[header::REFERRER_POLICY], "no-referrer");
            assert_eq!(h[header::X_FRAME_OPTIONS], "DENY");
            assert_eq!(h[header::CONTENT_SECURITY_POLICY], super::super::CSP);
            assert_eq!(h[header::CACHE_CONTROL], "no-store");
        }

        #[tokio::test]
        async fn without_web_dir_root_is_404_and_api_404_is_json() {
            let app = super::super::router_with(test_state(), None);
            let (s, _, b) = call(app.clone(), "GET", "/").await;
            assert_eq!(s, StatusCode::NOT_FOUND);
            assert!(b.is_empty());
            let (s, _, b) = call(app, "GET", "/api/v2/x").await;
            assert_json_404(s, &b);
        }

        #[tokio::test]
        async fn existing_route_wrong_method_stays_405() {
            let web = TempWeb::new();
            let (s, _, _) = call(app_with_ui(&web), "POST", "/health/live").await;
            assert_eq!(s, StatusCode::METHOD_NOT_ALLOWED);
        }

        #[tokio::test]
        async fn new_report_routes_exist_and_require_auth() {
            let id = "00000000-0000-0000-0000-000000000001";
            for uri in [
                format!("/api/v1/reports/{id}/preview"),
                format!("/api/v1/reports/{id}/parameters/Regiao/values"),
                format!("/api/v1/reports/{id}/render"),
            ] {
                let (s, _, b) = call(app_with_ui(&TempWeb::new()), "POST", &uri).await;
                assert_eq!(s, StatusCode::UNAUTHORIZED, "{uri}: {}", String::from_utf8_lossy(&b));
                let (s, _, _) = call(app_with_ui(&TempWeb::new()), "GET", &uri).await;
                assert_eq!(s, StatusCode::METHOD_NOT_ALLOWED, "{uri} só aceita POST");
            }
        }

        #[tokio::test]
        async fn folder_routes_require_auth_and_method() {
            let app = || app_with_ui(&TempWeb::new());
            for (m, uri) in [
                ("GET", "/api/v1/folders"),
                ("POST", "/api/v1/folders"),
                ("DELETE", "/api/v1/folders?path=/Vendas"),
                ("POST", "/api/v1/reports/move"),
                ("GET", "/api/v1/api-tokens"),
                ("POST", "/api/v1/api-tokens"),
                ("DELETE", "/api/v1/api-tokens/00000000-0000-0000-0000-000000000001"),
            ] {
                let (s, _, b) = call(app(), m, uri).await;
                assert_eq!(s, StatusCode::UNAUTHORIZED, "{m} {uri}: {}", String::from_utf8_lossy(&b));
            }
            // /reports/move não pode cair em /reports/{id}
            let (s, _, _) = call(app(), "GET", "/api/v1/reports/move").await;
            assert_eq!(s, StatusCode::METHOD_NOT_ALLOWED);
        }

        #[tokio::test]
        async fn data_source_binding_and_test_routes_require_auth_and_method() {
            let id = "00000000-0000-0000-0000-000000000001";
            let app = || app_with_ui(&TempWeb::new());
            // GET/PUT em /reports/{id}/data-sources
            let uri = format!("/api/v1/reports/{id}/data-sources");
            for m in ["GET", "PUT"] {
                let (s, _, _) = call(app(), m, &uri).await;
                assert_eq!(s, StatusCode::UNAUTHORIZED, "{m} {uri}");
            }
            let (s, _, _) = call(app(), "POST", &uri).await;
            assert_eq!(s, StatusCode::METHOD_NOT_ALLOWED, "{uri}");
            // rotas de teste: só POST
            for uri in [
                format!("/api/v1/reports/{id}/data-sources/Producao/test"),
                format!("/api/v1/data-sources/{id}/test"),
                "/api/v1/data-sources/test".to_string(),
            ] {
                let (s, _, b) = call(app(), "POST", &uri).await;
                assert_eq!(s, StatusCode::UNAUTHORIZED, "{uri}: {}", String::from_utf8_lossy(&b));
                let (s, _, _) = call(app(), "GET", &uri).await;
                assert_eq!(s, StatusCode::METHOD_NOT_ALLOWED, "{uri} só aceita POST");
            }
        }

        #[test]
        fn validate_web_dir_requires_index() {
            let web = TempWeb::new();
            assert!(crate::config::validate_web_dir(web.path().to_path_buf()).is_some());
            assert!(crate::config::validate_web_dir(web.path().join("assets")).is_none());
        }
    }
}
