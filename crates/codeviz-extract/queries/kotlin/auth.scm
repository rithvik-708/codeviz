;; requires: PreAuthorize | Secured | RolesAllowed | oauth2ResourceServer | oauth2Login

; @PreAuthorize("hasRole('ADMIN')")
(annotation
  (constructor_invocation
    (user_type (type_identifier) @_a)
    (value_arguments . (value_argument . (_) @detail)))
  (#any-of? @_a "PreAuthorize" "Secured" "RolesAllowed")
  (#set! fact "auth")
  (#set! mechanism "Spring Security")) @fact

; http.oauth2ResourceServer { ... } / oauth2Login { ... }
(call_expression
  (navigation_expression
    (navigation_suffix (simple_identifier) @_o))
  (#eq? @_o "oauth2ResourceServer")
  (#set! fact "auth")
  (#set! mechanism "JWT")
  (#set! detail "OAuth2 resource server")) @fact

(call_expression
  (simple_identifier) @_o
  (#eq? @_o "oauth2ResourceServer")
  (#set! fact "auth")
  (#set! mechanism "JWT")
  (#set! detail "OAuth2 resource server")) @fact
