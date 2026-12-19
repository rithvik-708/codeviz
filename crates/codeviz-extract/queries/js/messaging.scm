;; requires: kafkajs | amqplib | amqp | bullmq | bull | nats

; kafkajs: producer.send({ topic: "orders", messages })
(call_expression
  function: (member_expression
    object: [(identifier) (member_expression)] @_p
    property: (property_identifier) @_s)
  arguments: (arguments
    (object (pair key: (property_identifier) @_k value: (string) @topic)))
  (#match? @_p "[Pp]roducer$")
  (#eq? @_s "send")
  (#eq? @_k "topic")
  (#set! fact "message")
  (#set! system "Kafka")
  (#set! direction "produce")) @fact

; kafkajs: consumer.subscribe({ topic: "orders" }) / { topics: ["a", "b"] }
(call_expression
  function: (member_expression
    object: [(identifier) (member_expression)] @_c
    property: (property_identifier) @_s)
  arguments: (arguments
    (object (pair key: (property_identifier) @_k value: (string) @topic)))
  (#match? @_c "[Cc]onsumer$")
  (#eq? @_s "subscribe")
  (#eq? @_k "topic")
  (#set! fact "message")
  (#set! system "Kafka")
  (#set! direction "consume")) @fact

(call_expression
  function: (member_expression
    object: [(identifier) (member_expression)] @_c
    property: (property_identifier) @_s)
  arguments: (arguments
    (object (pair key: (property_identifier) @_k value: (array (string) @topic))))
  (#match? @_c "[Cc]onsumer$")
  (#eq? @_s "subscribe")
  (#eq? @_k "topics")
  (#set! fact "message")
  (#set! system "Kafka")
  (#set! direction "consume")) @fact

; amqplib: channel.sendToQueue("q") / channel.publish("exchange", ...) / channel.consume("q")
(call_expression
  function: (member_expression
    object: [(identifier) (member_expression)] @_c
    property: (property_identifier) @_s)
  arguments: (arguments . (string) @topic)
  (#match? @_c "(ch|channel|chan)$")
  (#any-of? @_s "sendToQueue" "publish")
  (#set! fact "message")
  (#set! system "RabbitMQ")
  (#set! direction "produce")) @fact

(call_expression
  function: (member_expression
    object: [(identifier) (member_expression)] @_c
    property: (property_identifier) @_s)
  arguments: (arguments . (string) @topic)
  (#match? @_c "(ch|channel|chan)$")
  (#eq? @_s "consume")
  (#set! fact "message")
  (#set! system "RabbitMQ")
  (#set! direction "consume")) @fact

; BullMQ: new Queue("emails") produces, new Worker("emails", fn) consumes
((new_expression
   constructor: (identifier) @_q
   arguments: (arguments . (string) @topic)) @fact
  (#eq? @_q "Queue")
  (#set! fact "message") (#set! system "BullMQ") (#set! direction "produce"))

((new_expression
   constructor: (identifier) @_q
   arguments: (arguments . (string) @topic)) @fact
  (#eq? @_q "Worker")
  (#set! fact "message") (#set! system "BullMQ") (#set! direction "consume"))

; NATS: nc.publish("subject") / nc.subscribe("subject")
(call_expression
  function: (member_expression
    object: [(identifier) (member_expression)] @_n
    property: (property_identifier) @_p)
  arguments: (arguments . (string) @topic)
  (#match? @_n "(nc|nats|js)$")
  (#eq? @_p "publish")
  (#set! fact "message")
  (#set! system "NATS")
  (#set! direction "produce")) @fact

(call_expression
  function: (member_expression
    object: [(identifier) (member_expression)] @_n
    property: (property_identifier) @_p)
  arguments: (arguments . (string) @topic)
  (#match? @_n "(nc|nats|js)$")
  (#eq? @_p "subscribe")
  (#set! fact "message")
  (#set! system "NATS")
  (#set! direction "consume")) @fact
