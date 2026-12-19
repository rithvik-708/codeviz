;; requires: jsonwebtoken | oauth2 | axum_login | actix_identity | tower_sessions

; jsonwebtoken::decode::<Claims>(...) / encode(...)
(call_expression
  function: [(identifier) @detail
             (scoped_identifier name: (identifier) @detail)
             (generic_function function: [(identifier) @detail (scoped_identifier name: (identifier) @detail)])]
  (#any-of? @detail "decode" "encode")
  (#set! requires "jsonwebtoken")
  (#set! fact "auth")
  (#set! mechanism "JWT")) @fact

; oauth2::basic::BasicClient::new(...)
((scoped_identifier) @_f @fact
  (#match? @_f "BasicClient::new$")
  (#set! requires "oauth2")
  (#set! fact "auth") (#set! mechanism "OAuth2"))
