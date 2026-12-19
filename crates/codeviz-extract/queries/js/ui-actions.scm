;; grammars: tsx | javascript
; User events: the engine follows the handler (inline, or a function in the
; same file) and keeps the action only when it calls or navigates somewhere.

; <form onSubmit={...}>  <button onClick={...}>  <Pressable onPress={...}>
(jsx_attribute
  (property_identifier) @event
  (jsx_expression (_) @handler)
  (#match? @event "^on(Submit|Click|Press|DoubleClick)$")
  (#set! fact "action")) @fact

; <form action={createOrder}>: a server action
(jsx_opening_element
  name: (identifier) @_form
  attribute: (jsx_attribute
    (property_identifier) @_attr
    (jsx_expression (_) @handler)) @fact
  (#eq? @_form "form")
  (#eq? @_attr "action")
  (#set! fact "action")
  (#set! event "submit"))
