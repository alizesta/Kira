from __future__ import annotations

import pytest

from kira.core.contracts import EmotionProjection, InitiativeContext, MemoryCandidate, MessageAffect


def test_initiative_context_rejects_cross_character_memory_candidates():
    emotion = EmotionProjection(
        character_id="kira", observed_at=100.0, dominant_state="calm",
        intensity=30.0, energy=70.0, last_interaction_at=90.0,
    )
    candidate = MemoryCandidate(
        character_id="ren", candidate_id="event-1", kind="event",
        text="A remembered event", created_at=80.0,
    )
    context = InitiativeContext(
        character_id="kira", evaluated_at=100.0,
        emotion=emotion, candidates=(candidate,),
    )
    with pytest.raises(ValueError, match="mismatched scope"):
        context.validate()


def test_memory_candidate_requires_versioned_shape_and_supported_kind():
    candidate = MemoryCandidate.from_mapping({
        "contract_version": 1, "character_id": "mika", "candidate_id": "promise-1",
        "kind": "promise", "text": "A promise", "created_at": 10.0,
        "relevance": None,
    })
    assert candidate.to_mapping()["id"] == "promise-1"
    with pytest.raises(ValueError, match="invalid memory candidate content"):
        MemoryCandidate.from_mapping({
            "contract_version": 1, "character_id": "mika", "candidate_id": "fact-1",
            "kind": "fact", "text": "Not an Initiative event", "created_at": 10.0,
            "relevance": None,
        })


def test_emotion_projection_rejects_future_last_interaction():
    projection = EmotionProjection(
        character_id="ren", observed_at=10.0, dominant_state="curious",
        intensity=40.0, energy=60.0, last_interaction_at=11.0,
    )
    with pytest.raises(ValueError, match="after projection time"):
        projection.validate()


def test_message_affect_requires_matching_version_and_character_scope():
    affect = MessageAffect.from_mapping({
        "contract_version": 1, "character_id": "kira", "message_id": "msg-7",
        "occurred_at": 20.0, "state_labels": ["calm", "curious"], "confidence": 0.9,
    })
    assert affect.to_mapping()["state_labels"] == ["calm", "curious"]
    with pytest.raises(ValueError, match="safe ASCII ID"):
        MessageAffect.from_mapping({
            "contract_version": 1, "character_id": "kira/ren", "message_id": "msg-7",
            "occurred_at": 20.0, "state_labels": [], "confidence": 1.0,
        })
