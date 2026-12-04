package ai.kira.mobile.platform.notifications

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class NotificationPrivacyFilterTest {
    @Test
    fun allowsOrdinaryNonSensitiveNotificationText() {
        assertTrue(NotificationPrivacyFilter.isSafe("Weather", "Rain expected this evening"))
    }

    @Test
    fun rejectsAuthenticationAndRecoveryContent() {
        assertFalse(NotificationPrivacyFilter.isSafe("Your verification code", "Use this code to sign in"))
        assertFalse(NotificationPrivacyFilter.isSafe("Password changed", "Your password was updated"))
        assertFalse(NotificationPrivacyFilter.isSafe("Account recovery", "A recovery code was generated"))
    }

    @Test
    fun rejectsFinancialAndMedicalContent() {
        assertFalse(NotificationPrivacyFilter.isSafe("Bank alert", "A transaction was completed"))
        assertFalse(NotificationPrivacyFilter.isSafe("Health update", "Your prescription is ready"))
    }

    @Test
    fun rejectsPersianAuthenticationAndPhoneContent() {
        assertFalse(NotificationPrivacyFilter.isSafe("پیام", "کد تأیید شما ۱۲۳۴۵۶ است"))
        assertFalse(NotificationPrivacyFilter.isSafe("بانک", "تراکنش جدید ثبت شد"))
        assertFalse(NotificationPrivacyFilter.isSafe("پیام", "با شماره ۰۹۱۲۳۴۵۶۷۸۹ تماس بگیر"))
    }

    @Test
    fun rejectsDirectIdentifiersAndNumericTokens() {
        assertFalse(NotificationPrivacyFilter.isSafe("Message", "Contact user@example.com"))
        assertFalse(NotificationPrivacyFilter.isSafe("Message", "Call +1 (201) 555-0188"))
        assertFalse(NotificationPrivacyFilter.isSafe("Message", "Your reference is 482913"))
    }

    @Test
    fun rejectsOversizedContent() {
        assertFalse(NotificationPrivacyFilter.isSafe("x".repeat(241), ""))
    }
}
