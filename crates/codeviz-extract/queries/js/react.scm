;; framework: React Router
;; requires: react-router | @tanstack/react-router | @remix-run

; createBrowserRouter([{ path: "/orders/:id", element: <Order /> }])
(object
  (pair
    key: (property_identifier) @_k
    value: [(string) (template_string)] @path) @fact
  (pair key: (property_identifier) @_e)
  (#eq? @_k "path")
  (#any-of? @_e "element" "Component" "component" "lazy" "loader" "children")
  (#set! fact "route")
  (#set! method "PAGE"))

; { path: "/orders", Component: Orders }
(object
  (pair
    key: (property_identifier) @_k
    value: [(string) (template_string)] @path) @fact
  (pair
    key: (property_identifier) @_c
    value: (identifier) @handler)
  (#eq? @_k "path")
  (#eq? @_c "Component")
  (#set! fact "route")
  (#set! method "PAGE"))
