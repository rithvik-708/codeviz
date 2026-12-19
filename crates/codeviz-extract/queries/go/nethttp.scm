;; framework: net/http
;; requires: net/http

; http.HandleFunc("/orders", h) / mux.HandleFunc("GET /orders/{id}", h) (Go 1.22 patterns)
(call_expression
  function: (selector_expression
    operand: (_) @router
    field: (field_identifier) @_h)
  arguments: (argument_list . [(interpreted_string_literal) (raw_string_literal)] @path)
  (#any-of? @_h "HandleFunc" "Handle")
  (#match? @path "^[\"`]([A-Z]+ +)?/")
  (#set! method_in_path "1")
  (#set! fact "route")) @fact
