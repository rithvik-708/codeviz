;; framework: Actix Web
;; requires: actix_web | actix-web

; #[get("/orders/{id}")] async fn show(...)
(attribute_item
  (attribute
    (identifier) @method
    arguments: (token_tree . (string_literal) @path))
  (#any-of? @method "get" "post" "put" "patch" "delete" "head" "options" "trace")
  (#set! fact "route")) @fact

; .route("/orders", web::post().to(create))
(call_expression
  function: (field_expression field: (field_identifier) @_r)
  arguments: (arguments . (string_literal) @path . (_) @chain) @fact
  (#eq? @_r "route")
  (#set! fact "route")
  (#set! methods_from "chain"))

; web::resource("/orders/{id}").route(web::get().to(show))
(call_expression
  function: (field_expression
    value: (call_expression
      function: (scoped_identifier name: (identifier) @_res)
      arguments: (arguments . (string_literal) @path))
    field: (field_identifier) @_r)
  arguments: (arguments . (_) @chain) @fact
  (#eq? @_res "resource")
  (#eq? @_r "route")
  (#set! fact "route")
  (#set! methods_from "chain"))

; web::scope("/api")
(call_expression
  function: (scoped_identifier name: (identifier) @_s)
  arguments: (arguments . (string_literal) @prefix) @fact
  (#eq? @_s "scope")
  (#set! fact "mount"))
