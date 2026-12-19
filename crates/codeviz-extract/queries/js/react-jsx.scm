;; framework: React Router
;; requires: react-router
;; grammars: tsx | javascript

; <Route path="/orders/:id" element={<Order />} />
(jsx_self_closing_element
  name: (identifier) @_r
  attribute: (jsx_attribute (property_identifier) @_p (string) @path)
  (#eq? @_r "Route")
  (#eq? @_p "path")
  (#set! fact "route")
  (#set! method "PAGE")) @fact

(jsx_opening_element
  name: (identifier) @_r
  attribute: (jsx_attribute (property_identifier) @_p (string) @path)
  (#eq? @_r "Route")
  (#eq? @_p "path")
  (#set! fact "route")
  (#set! method "PAGE")) @fact

; Same routes with their screen component, which wins over the patterns above.
; { path: "/orders", element: <Orders /> }
(object
  (pair
    key: (property_identifier) @_k
    value: [(string) (template_string)] @path) @fact
  (pair
    key: (property_identifier) @_e
    value: [
      (jsx_self_closing_element name: (identifier) @handler)
      (jsx_element open_tag: (jsx_opening_element name: (identifier) @handler))
    ])
  (#eq? @_k "path")
  (#eq? @_e "element")
  (#match? @handler "^[A-Z]")
  (#set! fact "route")
  (#set! method "PAGE"))

; <Route path="/orders" element={<Orders />} />
(jsx_self_closing_element
  name: (identifier) @_r
  attribute: (jsx_attribute (property_identifier) @_p (string) @path)
  attribute: (jsx_attribute
    (property_identifier) @_el
    (jsx_expression [
      (jsx_self_closing_element name: (identifier) @handler)
      (jsx_element open_tag: (jsx_opening_element name: (identifier) @handler))
    ]))
  (#eq? @_r "Route")
  (#eq? @_p "path")
  (#eq? @_el "element")
  (#match? @handler "^[A-Z]")
  (#set! fact "route")
  (#set! method "PAGE")) @fact

(jsx_opening_element
  name: (identifier) @_r
  attribute: (jsx_attribute (property_identifier) @_p (string) @path)
  attribute: (jsx_attribute
    (property_identifier) @_el
    (jsx_expression [
      (jsx_self_closing_element name: (identifier) @handler)
      (jsx_element open_tag: (jsx_opening_element name: (identifier) @handler))
    ]))
  (#eq? @_r "Route")
  (#eq? @_p "path")
  (#eq? @_el "element")
  (#match? @handler "^[A-Z]")
  (#set! fact "route")
  (#set! method "PAGE")) @fact
