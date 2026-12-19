package com.acme.orders;

import org.springframework.kafka.annotation.KafkaListener;
import org.springframework.stereotype.Component;

@Component
public class PaymentListener {
    private final OrderRepository orderRepository;

    public PaymentListener(OrderRepository orderRepository) {
        this.orderRepository = orderRepository;
    }

    @KafkaListener(topics = "payments.created")
    public void onPayment(String orderId) {
        orderRepository.findById(Long.valueOf(orderId)).ifPresent(o -> {
            o.setPaid(true);
            orderRepository.save(o);
        });
    }
}
