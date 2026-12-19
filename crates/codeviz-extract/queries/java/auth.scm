;; requires: PreAuthorize | Secured | RolesAllowed | oauth2ResourceServer | Jwts | oauth2Login

; @PreAuthorize("hasRole('ADMIN')") / @Secured("ROLE_ADMIN") / @RolesAllowed("ADMIN")
(annotation
  name: (identifier) @_a
  arguments: (annotation_argument_list . (_) @detail)
  (#any-of? @_a "PreAuthorize" "Secured" "RolesAllowed")
  (#set! fact "auth")
  (#set! mechanism "Spring Security")) @fact

; http.oauth2ResourceServer(...) / http.oauth2Login(...)
(method_invocation
  name: (identifier) @_o
  (#eq? @_o "oauth2ResourceServer")
  (#set! fact "auth")
  (#set! mechanism "JWT")
  (#set! detail "OAuth2 resource server")) @fact

(method_invocation
  name: (identifier) @_o
  (#eq? @_o "oauth2Login")
  (#set! fact "auth")
  (#set! mechanism "OAuth2")) @fact

; jjwt: Jwts.parser() / Jwts.builder()
(method_invocation
  object: (identifier) @_j
  name: (identifier) @detail
  (#eq? @_j "Jwts")
  (#set! fact "auth")
  (#set! mechanism "JWT")) @fact
