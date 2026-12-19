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
