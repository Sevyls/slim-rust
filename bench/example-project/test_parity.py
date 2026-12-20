import json
import unittest

from parity import norm_activity


class ActivityNormalizationTest(unittest.TestCase):
    def test_only_equal_timestamp_rows_are_reordered(self):
        def row(id, time):
            return {"id": id, "datetime": {"date": time}, "action": str(id)}

        one = {"day": [row(3, "12:02"), row(2, "12:01"), row(1, "12:01")]}
        two = {"day": [row(3, "12:02"), row(1, "12:01"), row(2, "12:01")]}
        self.assertEqual(norm_activity(json.dumps(one)), norm_activity(json.dumps(two)))
        two["day"] = [row(1, "12:01"), row(2, "12:01"), row(3, "12:02")]
        self.assertNotEqual(norm_activity(json.dumps(one)), norm_activity(json.dumps(two)))

    def test_changed_contents_still_differ(self):
        first = {"day": [{"id": 1, "datetime": {"date": "12:01"}, "action": "a"}]}
        second = {"day": [{"id": 1, "datetime": {"date": "12:01"}, "action": "b"}]}
        self.assertNotEqual(norm_activity(json.dumps(first)), norm_activity(json.dumps(second)))


if __name__ == "__main__":
    unittest.main()
