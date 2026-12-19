;; requires: next/navigation | next/router | react-router | @remix-run | @tanstack/react-router | expo-router
; Moving to another screen from code. Targets must be paths (`/orders`).

; router.push("/orders"), router.replace(...), history.push(...)
(call_expression
  function: (member_expression
    object: (identifier) @_obj
    property: (property_identifier) @_m) @via
  arguments: (arguments . (_) @target)
  (#match? @_obj "^(router|history|navigation|nav)$")
  (#any-of? @_m "push" "replace" "navigate")
  (#set! fact "navigate")) @fact

; navigate("/orders"), redirect("/login")
(call_expression
  function: (identifier) @via
  arguments: (arguments . (_) @target)
  (#any-of? @via "navigate" "redirect" "permanentRedirect")
  (#set! fact "navigate")) @fact
