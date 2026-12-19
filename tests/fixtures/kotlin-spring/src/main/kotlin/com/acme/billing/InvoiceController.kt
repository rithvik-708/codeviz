package com.acme.billing

import org.springframework.kafka.core.KafkaTemplate
import org.springframework.security.access.prepost.PreAuthorize
import org.springframework.web.bind.annotation.*
import org.springframework.web.reactive.function.client.WebClient

@RestController
@RequestMapping("/api/invoices")
class InvoiceController(
    private val invoiceRepository: InvoiceRepository,
    private val kafkaTemplate: KafkaTemplate<String, String>,
    private val webClient: WebClient,
) {
    @GetMapping("/{id}")
    fun get(@PathVariable id: Long): Invoice = invoiceRepository.findById(id).orElseThrow()

    @PostMapping
    @PreAuthorize("hasRole('ADMIN')")
    fun create(@RequestBody invoice: Invoice): Invoice {
        val saved = invoiceRepository.save(invoice)
        kafkaTemplate.send("invoices.created", "${saved.id}")
        charge(saved)
        return saved
    }

    private fun charge(invoice: Invoice) {
        webClient.post().uri("http://payments:8080/api/v1/payments").retrieve()
    }
}
