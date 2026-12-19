;; requires: passport | jsonwebtoken | jose | next-auth | @auth/ | @clerk | @nestjs/passport | firebase/auth | @supabase | @auth0

; passport.authenticate("google") / passport.use(new GoogleStrategy(...))
(call_expression
  function: (member_expression object: (identifier) @_p property: (property_identifier) @_a)
  arguments: (arguments . (string) @detail)
  (#eq? @_p "passport")
  (#eq? @_a "authenticate")
  (#set! fact "auth")
  (#set! mechanism "Passport")) @fact

(call_expression
  function: (member_expression object: (identifier) @_p property: (property_identifier) @_u)
  arguments: (arguments . (new_expression constructor: (identifier) @detail))
  (#eq? @_p "passport")
  (#eq? @_u "use")
  (#set! fact "auth")
  (#set! mechanism "Passport")) @fact

; jwt.verify(...) / jwt.sign(...) / jwtVerify(...) (jose)
(call_expression
  function: (member_expression object: (identifier) @_j property: (property_identifier) @detail)
  (#eq? @_j "jwt")
  (#any-of? @detail "verify" "sign" "decode")
  (#set! fact "auth")
  (#set! mechanism "JWT")) @fact

((call_expression function: (identifier) @detail) @fact
  (#any-of? @detail "jwtVerify" "SignJWT")
  (#set! fact "auth") (#set! mechanism "JWT"))

((new_expression constructor: (identifier) @detail) @fact
  (#eq? @detail "SignJWT")
  (#set! fact "auth") (#set! mechanism "JWT"))

; NextAuth / Auth.js: NextAuth({...}), getServerSession(), GoogleProvider({...})
((call_expression function: (identifier) @_n) @fact
  (#any-of? @_n "NextAuth" "getServerSession")
  (#set! fact "auth") (#set! mechanism "NextAuth"))

((call_expression function: (identifier) @detail) @fact
  (#match? @detail "^[A-Z][A-Za-z]*Provider$")
  (#set! requires "next-auth")
  (#set! fact "auth") (#set! mechanism "NextAuth"))

; Clerk
((call_expression function: (identifier) @detail) @fact
  (#any-of? @detail "clerkMiddleware" "authMiddleware" "requireAuth" "withClerkMiddleware")
  (#set! requires "@clerk")
  (#set! fact "auth") (#set! mechanism "Clerk"))

; NestJS: @UseGuards(AuthGuard("jwt")) / @UseGuards(JwtAuthGuard)
(decorator
  (call_expression
    function: (identifier) @_u
    arguments: (arguments
      (call_expression
        function: (identifier) @_a
        arguments: (arguments . (string) @detail))))
  (#eq? @_u "UseGuards")
  (#eq? @_a "AuthGuard")
  (#set! fact "auth")
  (#set! mechanism "NestJS guard")) @fact

(decorator
  (call_expression
    function: (identifier) @_u
    arguments: (arguments (identifier) @detail))
  (#eq? @_u "UseGuards")
  (#match? @detail "Auth|Jwt|Session|Role")
  (#set! fact "auth")
  (#set! mechanism "NestJS guard")) @fact

; Firebase Auth / Supabase Auth / Auth0
((call_expression function: (identifier) @detail) @fact
  (#match? @detail "^(signInWith|createUserWith|onAuthStateChanged$|getAuth$)")
  (#set! requires "firebase")
  (#set! fact "auth") (#set! mechanism "Firebase Auth"))

(call_expression
  function: (member_expression
    object: (member_expression property: (property_identifier) @_a)
    property: (property_identifier) @detail)
  (#eq? @_a "auth")
  (#match? @detail "^(signIn|signUp|getUser|getSession|exchangeCode)")
  (#set! requires "@supabase")
  (#set! fact "auth")
  (#set! mechanism "Supabase Auth")) @fact

((call_expression function: (identifier) @detail) @fact
  (#any-of? @detail "useAuth0" "withAuthenticationRequired" "Auth0Provider")
  (#set! fact "auth") (#set! mechanism "Auth0"))
