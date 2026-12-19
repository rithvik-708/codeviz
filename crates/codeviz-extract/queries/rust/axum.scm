;; framework: Axum
;; requires: axum

; Router::new().route("/orders/{id}", get(show).delete(remove))
; The evidence points at the argument list, so each route in a chain gets its own line.
(call_expression
  function: (field_expression field: (field_identifier) @_r)
  arguments: (arguments . (string_literal) @path . (_) @chain) @fact
  (#eq? @_r "route")
  (#set! fact "route")
  (#set! methods_from "chain"))

; .nest("/api", api_router())
(call_expression
  function: (field_expression field: (field_identifier) @_n)
  arguments: (arguments . (string_literal) @prefix . (_) @target) @fact
  (#any-of? @_n "nest" "nest_service")
  (#set! fact "mount"))
