;; requires: KafkaTemplate | KafkaListener | RabbitTemplate | RabbitListener | JmsTemplate | JmsListener | StreamBridge

; kafkaTemplate.send("orders.created", order)
(method_invocation
  name: (identifier) @_s
  arguments: (argument_list . (string_literal) @topic)
  (#eq? @_s "send")
  (#set! requires "KafkaTemplate")
  (#set! fact "message")
  (#set! system "Kafka")
  (#set! direction "produce")) @fact

; @KafkaListener(topics = "payments") / topics = {"a", "b"}
(annotation
  name: (identifier) @_l
  arguments: (annotation_argument_list
    (element_value_pair key: (identifier) @_k value: (_) @topic))
  (#eq? @_l "KafkaListener")
  (#eq? @_k "topics")
  (#set! fact "message")
  (#set! system "Kafka")
  (#set! direction "consume")) @fact

; rabbitTemplate.convertAndSend("exchange", "routing.key", msg)
(method_invocation
  name: (identifier) @_s
  arguments: (argument_list . (string_literal) . (string_literal) @topic)
  (#eq? @_s "convertAndSend")
  (#set! requires "RabbitTemplate")
  (#set! fact "message")
  (#set! system "RabbitMQ")
  (#set! direction "produce")) @fact

; @RabbitListener(queues = "emails")
(annotation
  name: (identifier) @_l
  arguments: (annotation_argument_list
    (element_value_pair key: (identifier) @_k value: (_) @topic))
  (#eq? @_l "RabbitListener")
  (#eq? @_k "queues")
  (#set! fact "message")
  (#set! system "RabbitMQ")
  (#set! direction "consume")) @fact

; jmsTemplate.convertAndSend("queue", msg) / @JmsListener(destination = "queue")
(method_invocation
  name: (identifier) @_s
  arguments: (argument_list . (string_literal) @topic . (_))
  (#eq? @_s "convertAndSend")
  (#set! requires "JmsTemplate")
  (#set! fact "message")
  (#set! system "JMS")
  (#set! direction "produce")) @fact

(annotation
  name: (identifier) @_l
  arguments: (annotation_argument_list
    (element_value_pair key: (identifier) @_k value: (_) @topic))
  (#eq? @_l "JmsListener")
  (#eq? @_k "destination")
  (#set! fact "message")
  (#set! system "JMS")
  (#set! direction "consume")) @fact
