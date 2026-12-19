package com.acme.billing

import org.springframework.kafka.annotation.KafkaListener
import org.springframework.stereotype.Component

@Component
class OrderEvents(private val invoiceRepository: InvoiceRepository) {
    @KafkaListener(topics = ["orders.created"])
    fun onOrder(orderId: String) {
        invoiceRepository.save(Invoice(orderId = orderId))
    }
}
