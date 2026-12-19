;; framework: Fiber
;; requires: gofiber/fiber

; app.Get("/orders/:id", getOrder)
(call_expression
  function: (selector_expression
    operand: (_) @router
    field: (field_identifier) @method)
  arguments: (argument_list . [(interpreted_string_literal) (raw_string_literal)] @path)
  (#any-of? @method "Get" "Post" "Put" "Patch" "Delete" "Head" "Options" "All")
  (#match? @path "^[\"`](/|[\"`]$)")
  (#set! fact "route")) @fact

; api := app.Group("/api")
(short_var_declaration
  left: (expression_list . (identifier) @router)
  right: (expression_list . (call_expression
    function: (selector_expression
      operand: (identifier) @parent
      field: (field_identifier) @_g)
    arguments: (argument_list . [(interpreted_string_literal) (raw_string_literal)] @prefix)))
  (#eq? @_g "Group")
  (#set! fact "prefix"))
