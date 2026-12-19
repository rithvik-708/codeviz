;; framework: Gin
;; requires: gin-gonic/gin

; r.GET("/orders/:id", getOrder) / api.POST("/orders", h.create)
(call_expression
  function: (selector_expression
    operand: (_) @router
    field: (field_identifier) @method)
  arguments: (argument_list . [(interpreted_string_literal) (raw_string_literal)] @path)
  (#any-of? @method "GET" "POST" "PUT" "PATCH" "DELETE" "HEAD" "OPTIONS" "Any")
  (#match? @path "^[\"`](/|[\"`]$)")
  (#set! fact "route")) @fact

; api := r.Group("/api") / v1 := api.Group("/v1")
(short_var_declaration
  left: (expression_list . (identifier) @router)
  right: (expression_list . (call_expression
    function: (selector_expression
      operand: (identifier) @parent
      field: (field_identifier) @_g)
    arguments: (argument_list . [(interpreted_string_literal) (raw_string_literal)] @prefix)))
  (#eq? @_g "Group")
  (#set! fact "prefix"))
