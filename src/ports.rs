#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Ports(Vec<u16>);

impl Ports {
    pub fn parse(input: &str) -> Result<Self, &'static str> {
        if input.trim().is_empty() {
            return Ok(Self::default());
        }
        let mut ports = Vec::new();
        for field in input.split(',') {
            let field = field.trim();
            let port = field
                .parse::<u16>()
                .ok()
                .filter(|port| *port >= 1024 && field.bytes().all(|byte| byte.is_ascii_digit()))
                .ok_or("Enter TCP ports from 1024 to 65535, separated by commas.")?;
            if ports.contains(&port) {
                return Err("Each TCP port can only be assigned once per tab.");
            }
            if ports.len() == 16 {
                return Err("Publish at most 16 TCP ports per tab.");
            }
            ports.push(port);
        }
        Ok(Self(ports))
    }

    pub fn from_wire(input: &str) -> Option<Self> {
        if input == "-" {
            Some(Self::default())
        } else if input.is_empty() {
            None
        } else {
            Self::parse(input).ok()
        }
    }

    pub fn first(&self) -> Option<u16> {
        self.0.first().copied()
    }

    pub fn input(&self) -> String {
        self.0
            .iter()
            .map(u16::to_string)
            .collect::<Vec<_>>()
            .join(", ")
    }

    pub fn wire(&self) -> String {
        if self.0.is_empty() {
            "-".into()
        } else {
            self.input().replace(' ', "")
        }
    }
}

#[test]
fn port_lists_validate_duplicates_and_normalize_input() {
    assert_eq!(Ports::parse("4002, 8080").unwrap().wire(), "4002,8080");
    assert_eq!(Ports::parse("").unwrap().wire(), "-");
    assert!(Ports::parse("4002, 04002").is_err());
    assert!(Ports::parse("1023").is_err());
    assert!(Ports::parse("4002,").is_err());
}
