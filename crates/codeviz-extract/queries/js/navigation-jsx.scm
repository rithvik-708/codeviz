;; grammars: tsx | javascript
; Links to another screen. Targets must be paths (`/orders`), not URLs.

; <Link href="/orders">  <NavLink to="/orders">  <a href="/orders">
(jsx_opening_element
  name: (identifier) @via
  attribute: (jsx_attribute
    (property_identifier) @_attr
    [(string) (jsx_expression [(string) (template_string)])] @target)
  (#any-of? @via "Link" "NavLink" "a")
  (#any-of? @_attr "href" "to")
  (#set! fact "navigate")) @fact

; <Link href="/orders" />  <Navigate to="/login" />
(jsx_self_closing_element
  name: (identifier) @via
  attribute: (jsx_attribute
    (property_identifier) @_attr
    [(string) (jsx_expression [(string) (template_string)])] @target)
  (#any-of? @via "Link" "NavLink" "Navigate" "Redirect" "a")
  (#any-of? @_attr "href" "to")
  (#set! fact "navigate")) @fact
