package com.acme.orders;

import org.springframework.kafka.core.KafkaTemplate;
import org.springframework.security.access.prepost.PreAuthorize;
import org.springframework.web.bind.annotation.*;
import org.springframework.web.client.RestTemplate;

@RestController
@RequestMapping("/api/orders")
public class OrdersController {
    private final OrderRepository orderRepository;
    private final KafkaTemplate<String, String> kafkaTemplate;
    private final RestTemplate restTemplate = new RestTemplate();

    public OrdersController(OrderRepository orderRepository, KafkaTemplate<String, String> kafkaTemplate) {
        this.orderRepository = orderRepository;
        this.kafkaTemplate = kafkaTemplate;
    }

    @GetMapping("/{id}")
    public Order get(@PathVariable Long id) {
        return orderRepository.findById(id).orElseThrow();
    }

    @PostMapping
    @PreAuthorize("hasRole('USER')")
    public Order create(@RequestBody Order order) {
        Order saved = orderRepository.save(order);
        kafkaTemplate.send("orders.created", saved.getId().toString());
        reserveStock(saved);
        return saved;
    }

    @DeleteMapping("/{id}")
    @PreAuthorize("hasRole('ADMIN')")
    public void cancel(@PathVariable Long id) {
        orderRepository.deleteById(id);
        kafkaTemplate.send("orders.cancelled", id.toString());
    }

    private void reserveStock(Order order) {
        restTemplate.postForObject("http://inventory:8080/api/reservations", order, Void.class);
    }
}
