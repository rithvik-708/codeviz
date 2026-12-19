;; framework: Chi
;; requires: go-chi/chi

; r.Get("/orders/{id}", getOrder)
(call_expression
  function: (selector_expression
    operand: (_) @router
    field: (field_identifier) @method)
  arguments: (argument_list . [(interpreted_string_literal) (raw_string_literal)] @path)
  (#any-of? @method "Get" "Post" "Put" "Patch" "Delete" "Head" "Options")
  (#match? @path "^[\"`]/")
  (#set! fact "route")) @fact

; r.Route("/api", func(r chi.Router) { ... })
(call_expression
  function: (selector_expression field: (field_identifier) @_r)
  arguments: (argument_list . [(interpreted_string_literal) (raw_string_literal)] @prefix . (func_literal) @scope)
  (#eq? @_r "Route")
  (#set! fact "prefix"))

; r.Mount("/admin", adminRouter())
(call_expression
  function: (selector_expression field: (field_identifier) @_m)
  arguments: (argument_list . [(interpreted_string_literal) (raw_string_literal)] @prefix . (_) @target) @fact
  (#eq? @_m "Mount")
  (#set! fact "mount"))
