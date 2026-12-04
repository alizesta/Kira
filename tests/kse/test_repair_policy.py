from kira.kse.repair_policy import FaultSignature, RepairEvidence, assess_fault

SHA = "a" * 64


def _fault(reason="INDEX_STALE", confidence=1.0):
    return FaultSignature("f1", "index", reason, confidence, 1, True)


def _evidence(reproducible=True):
    return [RepairEvidence("f1", kind, SHA, reproducible) for kind in ("revision_mismatch", "source_available")]


PRE = ("index_is_derived", "clean_source_revision", "regenerable")


def test_eligible_only_with_full_evidence():
    assert assess_fault(_fault(), _evidence(), PRE).decision == "REPAIR_ELIGIBLE"


def test_unknown_fault_is_report_only():
    assert assess_fault(_fault("SOMETHING_ELSE"), _evidence(), PRE).decision == "REPORT_ONLY"


def test_non_reproducible_or_low_confidence_is_report_only():
    assert assess_fault(_fault(), _evidence(False), PRE).decision == "REPORT_ONLY"
    assert assess_fault(_fault(confidence=float("nan")), _evidence(), PRE).decision == "REPORT_ONLY"
