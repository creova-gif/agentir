pub fn healthcheck() -> &'static str {
    "ok"
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn smoke_test() {
        assert_eq!(healthcheck(), "ok");
    }
}
