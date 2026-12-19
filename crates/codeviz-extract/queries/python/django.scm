;; framework: Django
;; requires: django | rest_framework

; path("orders/<int:pk>/", views.order_detail)
(call
  function: (identifier) @_f
  arguments: (argument_list . (string) @path . (_) @handler)
  (#any-of? @_f "path" "re_path" "url")
  (#set! fact "route")
  (#set! method "ANY")) @fact

; path("api/", include("orders.urls")): a mount, not a route
(call
  function: (identifier) @_f
  arguments: (argument_list
    . (string) @prefix
    . (call
        function: (identifier) @_i
        arguments: (argument_list . (_) @target)))
  (#any-of? @_f "path" "re_path" "url")
  (#eq? @_i "include")
  (#set! fact "mount")) @fact

; path("admin/", admin.site.urls) / path("", router.urls): also a mount
(call
  function: (identifier) @_f
  arguments: (argument_list
    . (string) @prefix
    . (attribute attribute: (identifier) @_u) @target)
  (#any-of? @_f "path" "re_path" "url")
  (#eq? @_u "urls")
  (#set! fact "mount")) @fact

; DRF: router.register(r"orders", OrderViewSet)
(call
  function: (attribute
    object: (identifier) @_r
    attribute: (identifier) @_m)
  arguments: (argument_list . (string) @path . [(identifier) (attribute)] @handler)
  (#match? @_r "router$")
  (#eq? @_m "register")
  (#set! fact "route")
  (#set! method "ANY")) @fact
