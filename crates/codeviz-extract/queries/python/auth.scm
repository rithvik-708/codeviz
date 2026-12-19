;; requires: fastapi | flask_login | flask_jwt | django | rest_framework | jwt | jose | authlib

((call function: [(identifier) (attribute)] @_f) @fact
  (#match? @_f "OAuth2(PasswordBearer|AuthorizationCodeBearer)$")
  (#set! fact "auth") (#set! mechanism "OAuth2"))

((call function: [(identifier) (attribute)] @_f) @fact
  (#match? @_f "HTTPBearer$")
  (#set! fact "auth") (#set! mechanism "Bearer token"))

((call function: [(identifier) (attribute)] @_f) @fact
  (#match? @_f "HTTPBasic$")
  (#set! fact "auth") (#set! mechanism "HTTP Basic"))

; jwt.decode(...) / jwt.encode(...)
(call
  function: (attribute
    object: (identifier) @_j
    attribute: (identifier) @_d)
  (#eq? @_j "jwt")
  (#any-of? @_d "decode" "encode")
  (#set! fact "auth")
  (#set! mechanism "JWT")) @fact

; @login_required / @jwt_required()
(decorator
  [(identifier) @detail
   (attribute attribute: (identifier) @detail)
   (call function: [(identifier) @detail (attribute attribute: (identifier) @detail)])]
  (#any-of? @detail "login_required" "permission_required")
  (#set! fact "auth")
  (#set! mechanism "Session login")) @fact

(decorator
  [(identifier) @detail
   (attribute attribute: (identifier) @detail)
   (call function: [(identifier) @detail (attribute attribute: (identifier) @detail)])]
  (#any-of? @detail "jwt_required")
  (#set! fact "auth")
  (#set! mechanism "JWT")) @fact

; DRF: permission_classes = [IsAuthenticated]
(assignment
  left: (identifier) @_p
  right: (list (identifier) @detail)
  (#eq? @_p "permission_classes")
  (#set! fact "auth")
  (#set! mechanism "DRF permissions")) @fact

; Authlib: oauth.register(name="google", ...)
(call
  function: (attribute
    object: (identifier) @_o
    attribute: (identifier) @_r)
  arguments: (argument_list
    (keyword_argument name: (identifier) @_k value: (string) @detail))
  (#eq? @_o "oauth")
  (#eq? @_r "register")
  (#eq? @_k "name")
  (#set! fact "auth")
  (#set! mechanism "OAuth")) @fact
