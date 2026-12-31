# Approval Rules

Link Approvals checks the binding between an owner response and one reviewed effect. It performs no storage, delivery or execution and depends only on the shared interaction contract and generic packages.

## Review and Decision

An authorization request requires one confirmation, a source-owned operation reference and a complete review whose digest matches the operation. The review describes capability, targets, lifetime and exact technical scope. The source derives these facts from its actual operation. Requester intent and untrusted tool hints cannot certify a narrower capability. Reply-only questions never enter permission states.

## One Yes, One Call

The rules say what an answer allows, and nothing runs here. The program that asked makes the call on a yes it reads, once at most, as [Question Files](../../../../../interactions/docs/more/libraries/interactions/questions.md#making-the-call) describes.

## Qualifications

A positive confirmation with additional user text cannot release the frozen operation. The question stays open for a plain yes or a no, and a narrower call needs a review of its own. Denial, dismissal and expiry leave the gate closed.
