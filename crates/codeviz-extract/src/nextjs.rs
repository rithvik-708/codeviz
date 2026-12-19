//! Next.js file-based routing: the route path comes from the file's location.

/// Segments that do not appear in the URL: route groups `(x)`, parallel slots
/// `@x`, private folders `_x`.
fn in_url(seg: &str) -> bool {
    !(seg.starts_with('(') && seg.ends_with(')')) && !seg.starts_with('@') && !seg.starts_with('_')
}

fn split(path: &str) -> (Vec<&str>, &str) {
    let mut segs: Vec<&str> = path.split('/').collect();
    let file = segs.pop().unwrap_or("");
    let stem = file.split('.').next().unwrap_or(file);
    (segs, stem)
}

/// `app/api/orders/[id]/route.ts` → `/api/orders/[id]`. Only for `route.*` files.
pub fn app_route(path: &str) -> Option<String> {
    let (dirs, stem) = split(path);
    if stem != "route" {
        return None;
    }
    app_path(&dirs)
}

/// `app/orders/[id]/page.tsx` → `/orders/[id]`. Only for `page.*` files.
pub fn app_page(path: &str) -> Option<String> {
    let (dirs, stem) = split(path);
    if stem != "page" {
        return None;
    }
    app_path(&dirs)
}

fn app_path(dirs: &[&str]) -> Option<String> {
    let i = dirs.iter().position(|s| *s == "app")?;
    let parts: Vec<&str> = dirs[i + 1..]
        .iter()
        .copied()
        .filter(|s| in_url(s))
        .collect();
    Some(format!("/{}", parts.join("/")))
}

/// `pages/api/orders/[id].ts` → `/api/orders/[id]` (`api` true), or
/// `pages/orders/index.tsx` → `/orders` (`api` false).
pub fn pages_route(path: &str, api: bool) -> Option<String> {
    let (dirs, stem) = split(path);
    let i = dirs.iter().position(|s| *s == "pages")?;
    let mut parts: Vec<&str> = dirs[i + 1..].to_vec();
    if parts.first().is_some_and(|s| *s == "api") != api || stem.starts_with('_') {
        return None;
    }
    if stem != "index" {
        parts.push(stem);
    }
    Some(format!("/{}", parts.join("/")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_routes() {
        assert_eq!(
            app_route("web/app/api/orders/[id]/route.ts").as_deref(),
            Some("/api/orders/[id]")
        );
        assert_eq!(
            app_route("src/app/(shop)/api/cart/route.js").as_deref(),
            Some("/api/cart")
        );
        assert_eq!(app_route("app/api/x/handler.ts"), None);
        assert_eq!(app_page("app/page.tsx").as_deref(), Some("/"));
        assert_eq!(
            app_page("app/@modal/orders/page.tsx").as_deref(),
            Some("/orders")
        );
        assert_eq!(
            pages_route("pages/api/orders/[id].ts", true).as_deref(),
            Some("/api/orders/[id]")
        );
        assert_eq!(
            pages_route("pages/api/index.ts", true).as_deref(),
            Some("/api")
        );
        assert_eq!(
            pages_route("pages/orders/index.tsx", false).as_deref(),
            Some("/orders")
        );
        assert_eq!(pages_route("pages/_app.tsx", false), None);
        assert_eq!(pages_route("pages/api/x.ts", false), None);
        assert_eq!(pages_route("src/components/x.tsx", false), None);
    }
}
