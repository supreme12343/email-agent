//! Inbox triage agent (deterministic rules, offline, no LLM, sends nothing).
//! Parses simple email blocks, classifies priority/category, suggests an
//! action, and drafts a reply from a template you must review before sending.

use std::env;
use std::fs;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Email {
    from: String,
    subject: String,
    date: String,
    body: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Priority {
    Low,
    Normal,
    High,
    Urgent,
}

impl Priority {
    fn label(&self) -> &'static str {
        match self {
            Priority::Low => "LOW",
            Priority::Normal => "NORMAL",
            Priority::High => "HIGH",
            Priority::Urgent => "URGENT",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Category {
    Billing,
    Support,
    Meeting,
    Job,
    Newsletter,
    Personal,
    Other,
}

impl Category {
    fn label(&self) -> &'static str {
        match self {
            Category::Billing => "billing",
            Category::Support => "support",
            Category::Meeting => "meeting",
            Category::Job => "job",
            Category::Newsletter => "newsletter",
            Category::Personal => "personal",
            Category::Other => "other",
        }
    }
}

#[derive(Debug, Clone)]
struct Triage {
    priority: Priority,
    category: Category,
    score: i32,
    reasons: Vec<String>,
    action: String,
    draft: String,
}

/// Format: blocks separated by a line of `---`, headers `From:`/`Subject:`/`Date:`,
/// blank line, then body. Unknown header lines are treated as body.
fn parse_emails(input: &str) -> Vec<Email> {
    let mut emails = Vec::new();
    for block in input.split("\n---") {
        let block = block.trim().trim_start_matches("---").trim();
        if block.is_empty() {
            continue;
        }
        let mut email = Email::default();
        let mut body_lines: Vec<&str> = Vec::new();
        let mut in_body = false;
        for line in block.lines() {
            if !in_body {
                if line.trim().is_empty() {
                    in_body = true;
                    continue;
                }
                if let Some((key, value)) = line.split_once(':') {
                    match key.trim().to_lowercase().as_str() {
                        "from" => { email.from = value.trim().to_string(); continue; }
                        "subject" => { email.subject = value.trim().to_string(); continue; }
                        "date" => { email.date = value.trim().to_string(); continue; }
                        _ => {}
                    }
                }
                in_body = true;
            }
            body_lines.push(line);
        }
        email.body = body_lines.join("\n").trim().to_string();
        if email.from.is_empty() { email.from = "unknown sender".into(); }
        if email.subject.is_empty() { email.subject = "(no subject)".into(); }
        emails.push(email);
    }
    emails
}

fn sender_name(from: &str) -> String {
    // "Asha Rao <asha@example.com>" -> "Asha"; "asha@example.com" -> "asha"
    let before = from.split('<').next().unwrap_or(from).trim();
    let first = before.split_whitespace().next().unwrap_or("there");
    let first = first.split('@').next().unwrap_or(first);
    let mut chars = first.chars();
    match chars.next() {
        Some(c) => c.to_uppercase().collect::<String>() + chars.as_str(),
        None => "there".into(),
    }
}

fn classify_category(text: &str) -> Category {
    let rules: &[(Category, &[&str])] = &[
        (Category::Newsletter, &["unsubscribe", "newsletter", "weekly digest", "view in browser"]),
        (Category::Billing, &["invoice", "payment", "billing", "refund", "charged", "receipt", "subscription renews"]),
        (Category::Job, &["interview", "application", "resume", "cv ", "job offer", "recruiter", "position"]),
        (Category::Meeting, &["meeting", "calendar invite", "agenda", "reschedule", "call at", "zoom", "meet at"]),
        (Category::Support, &["error", "bug", "not working", "broken", "help with", "issue", "password reset", "login"]),
        (Category::Personal, &["birthday", "dinner", "family", "holiday", "photos", "miss you"]),
    ];
    let mut best = (Category::Other, 0usize);
    for (cat, needles) in rules {
        let hits = needles.iter().filter(|n| text.contains(**n)).count();
        if hits > best.1 {
            best = (*cat, hits);
        }
    }
    best.0
}

fn triage(email: &Email) -> Triage {
    let text = format!("{} {} {}", email.subject, email.body, email.from).to_lowercase();
    let category = classify_category(&text);
    let mut score: i32 = 0;
    let mut reasons: Vec<String> = Vec::new();

    let weighted: &[(&str, i32, &str)] = &[
        ("urgent", 40, "says urgent"),
        ("asap", 35, "says ASAP"),
        ("immediately", 30, "says immediately"),
        ("deadline", 25, "mentions a deadline"),
        ("today", 15, "mentions today"),
        ("tomorrow", 10, "mentions tomorrow"),
        ("payment failed", 30, "payment failed"),
        ("overdue", 30, "overdue"),
        ("action required", 30, "action required"),
        ("please reply", 15, "asks for a reply"),
        ("question", 5, "contains a question"),
        ("?", 5, "asks a question"),
        ("unsubscribe", -40, "bulk/newsletter mail"),
        ("newsletter", -30, "newsletter"),
        ("no-reply", -20, "no-reply sender"),
        ("noreply", -20, "no-reply sender"),
        ("sale", -15, "promotional"),
        ("% off", -15, "promotional discount"),
    ];
    for (needle, points, reason) in weighted {
        if text.contains(needle) {
            score += points;
            reasons.push(format!("{reason} ({points:+})"));
        }
    }
    match category {
        Category::Billing => { score += 10; reasons.push("billing category (+10)".into()); }
        Category::Job => { score += 10; reasons.push("job category (+10)".into()); }
        Category::Newsletter => { score -= 10; reasons.push("newsletter category (-10)".into()); }
        _ => {}
    }
    if email.subject.to_uppercase().contains("URGENT") || email.subject.contains('!') {
        score += 10;
        reasons.push("emphatic subject (+10)".into());
    }

    let priority = if score >= 50 {
        Priority::Urgent
    } else if score >= 25 {
        Priority::High
    } else if score >= 0 {
        Priority::Normal
    } else {
        Priority::Low
    };

    let name = sender_name(&email.from);
    let (action, draft) = match (category, priority) {
        (Category::Newsletter, _) => (
            "Archive or read later; no reply needed.".to_string(),
            "(no reply drafted for newsletter mail)".to_string(),
        ),
        (Category::Billing, Priority::Urgent) | (Category::Billing, Priority::High) => (
            "Check the payment/invoice today, then reply confirming next step.".into(),
            format!("Hi {name},\n\nThanks for flagging this. I'm checking the billing issue now and will confirm the next step today.\n\nBest regards"),
        ),
        (Category::Meeting, _) => (
            "Confirm or propose an alternative time; add to calendar.".into(),
            format!("Hi {name},\n\nThanks for the invite. That time works for me — please send the agenda if there is one.\n\nBest regards"),
        ),
        (Category::Job, _) => (
            "Reply within one business day; attach requested documents.".into(),
            format!("Hi {name},\n\nThank you for getting in touch. I'd be glad to discuss this further — please let me know a time that suits you.\n\nBest regards"),
        ),
        (Category::Support, _) => (
            "Reproduce the issue, then reply with status or a workaround.".into(),
            format!("Hi {name},\n\nSorry you're hitting this. I'm looking into it and will update you with a fix or workaround shortly.\n\nBest regards"),
        ),
        (_, Priority::Urgent) => (
            "Reply today, even if only to acknowledge and give a timeline.".into(),
            format!("Hi {name},\n\nThanks for your message — I see this is urgent. I'm on it and will follow up today.\n\nBest regards"),
        ),
        _ => (
            "Reply when convenient; no deadline detected.".into(),
            format!("Hi {name},\n\nThanks for your email. I'll take a look and get back to you soon.\n\nBest regards"),
        ),
    };

    Triage { priority, category, score, reasons, action, draft }
}

fn print_report(emails: &[Email]) {
    let mut triaged: Vec<(&Email, Triage)> = emails.iter().map(|e| (e, triage(e))).collect();
    // Highest priority first, then highest score.
    triaged.sort_by(|a, b| b.1.priority.cmp(&a.1.priority).then(b.1.score.cmp(&a.1.score)));

    println!("Inbox: {} email(s), sorted by priority\n", triaged.len());
    for (i, (email, t)) in triaged.iter().enumerate() {
        println!("{}. [{}] [{}] score={}", i + 1, t.priority.label(), t.category.label(), t.score);
        println!("   From: {} | Subject: {}", email.from, email.subject);
        if !email.date.is_empty() {
            println!("   Date: {}", email.date);
        }
        println!("   Why: {}", if t.reasons.is_empty() { "no strong signals".into() } else { t.reasons.join("; ") });
        println!("   Suggested action: {}", t.action);
        println!("   Draft reply (review before sending):");
        for line in t.draft.lines() {
            println!("     {line}");
        }
        println!();
    }
    let urgent = triaged.iter().filter(|(_, t)| t.priority == Priority::Urgent).count();
    let low = triaged.iter().filter(|(_, t)| t.priority == Priority::Low).count();
    println!("Summary: {urgent} urgent, {low} low priority (safe to defer/archive).");
}

const SAMPLE: &str = "\
From: Nina Patel <billing@cloudhost.example>
Subject: URGENT: payment failed for your invoice
Date: 2026-12-31

Your payment failed and the invoice is now overdue. Please update your card today to avoid suspension.
---
From: Asha Rao <asha@example.com>
Subject: Meeting tomorrow?
Date: 2026-12-31

Hi, can we have a meeting tomorrow at 10 to discuss the agenda? Please reply to confirm.
---
From: Dev Weekly <news@devweekly.example>
Subject: Your weekly digest: 20% off courses
Date: 2026-12-30

This newsletter has the week's articles. Unsubscribe or view in browser.
---
From: Priya Nair <priya@company.example>
Subject: Interview for the developer position
Date: 2026-12-30

Thank you for your application. We would like to invite you to an interview next week. Please reply with your availability.
---
From: Sam Lee <sam@example.com>
Subject: App not working
Date: 2026-12-29

Hi, the login page shows an error and I cannot sign in. Is there a fix?
";

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    println!("email-agent — inbox triage (rules only, no LLM, sends nothing)\n");
    let input = if let Some(path) = args.first() {
        match fs::read_to_string(path) {
            Ok(t) => t,
            Err(e) => {
                eprintln!("could not read {path}: {e}");
                std::process::exit(2);
            }
        }
    } else {
        SAMPLE.to_string()
    };
    let emails = parse_emails(&input);
    if emails.is_empty() {
        println!("No emails parsed. Expected blocks separated by '---' with From:/Subject: headers.");
        return;
    }
    print_report(&emails);
    if args.is_empty() {
        println!("\nTip: `cargo run -- inbox.txt` triages your own file in the same format.");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_blocks_and_headers() {
        let emails = parse_emails(SAMPLE);
        assert_eq!(emails.len(), 5);
        assert_eq!(emails[0].subject, "URGENT: payment failed for your invoice");
        assert!(emails[0].body.contains("overdue"));
        assert_eq!(sender_name(&emails[1].from), "Asha");
    }

    #[test]
    fn urgent_billing_outranks_newsletter() {
        let emails = parse_emails(SAMPLE);
        let billing = triage(&emails[0]);
        let news = triage(&emails[2]);
        assert_eq!(billing.category, Category::Billing);
        assert_eq!(billing.priority, Priority::Urgent);
        assert_eq!(news.category, Category::Newsletter);
        assert_eq!(news.priority, Priority::Low);
        assert!(billing.score > news.score);
    }

    #[test]
    fn meeting_and_job_categories_with_drafts() {
        let emails = parse_emails(SAMPLE);
        let meeting = triage(&emails[1]);
        assert_eq!(meeting.category, Category::Meeting);
        assert!(meeting.draft.contains("Hi Asha"));
        let job = triage(&emails[3]);
        assert_eq!(job.category, Category::Job);
        assert!(job.action.contains("business day"));
    }
}
