;; requires: golang-jwt | oauth2 | casbin

; jwt.Parse(token, keyFunc) / jwt.ParseWithClaims(...) / jwt.NewWithClaims(...)
(call_expression
  function: (selector_expression
    operand: (identifier) @_j
    field: (field_identifier) @detail)
  (#eq? @_j "jwt")
  (#any-of? @detail "Parse" "ParseWithClaims" "NewWithClaims" "New")
  (#set! fact "auth")
  (#set! mechanism "JWT")) @fact

; oauth2.Config{...}
(composite_literal
  type: (qualified_type
    package: (package_identifier) @_p
    name: (type_identifier) @_t)
  (#eq? @_p "oauth2")
  (#eq? @_t "Config")
  (#set! fact "auth")
  (#set! mechanism "OAuth2")) @fact
